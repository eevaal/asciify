use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use asciify_capture::{CaptureSession, Counts, FrameMeta, Sample, Source};
use gpui::{AppContext, Context, Window};

use crate::{preview::PreviewRenderer, studio::Studio};

// GPUI may destroy the entity before its quit hooks run. Finish the final
// cancellation after the event loop exits, even on last-window close.
static EXIT: Mutex<Option<CaptureSession>> = Mutex::new(None);

pub(crate) fn join_on_exit() {
    if let Some(session) = EXIT.lock().unwrap().take() {
        let _ = session.finish();
    }
}

pub(crate) const TIMING_CAPACITY: usize = 4096;

#[derive(Default)]
pub(crate) struct Meter {
    pub(crate) submitted: u64,
    pub(crate) completed: u64,
    pub(crate) interval: Option<Duration>,
    pub(crate) timings: Option<Vec<[Duration; 3]>>,
    last: Option<(u64, Instant)>,
    history: VecDeque<(Instant, u64, u64)>,
}

impl Meter {
    // Keep the single publication slot until GPUI has painted it. A hidden or
    // slow window must not hold the producer indefinitely.
    fn awaiting_paint(&self, frame: FrameMeta, now: Instant) -> bool {
        self.last.is_none_or(|(seq, _)| seq < frame.sequence)
            && now.saturating_duration_since(frame.received) < Duration::from_millis(30)
    }

    pub(crate) fn paint(&mut self, meta: FrameMeta, processing: Duration) {
        if self.last.is_some_and(|(seq, _)| seq >= meta.sequence) {
            return;
        }
        let now = Instant::now();
        self.interval = self.last.map(|(_, time)| now - time);
        self.last = Some((meta.sequence, now));
        self.submitted += 1;
        if let Some(timings) = &mut self.timings
            && timings.len() < TIMING_CAPACITY
        {
            timings.push([
                processing,
                now - meta.received,
                self.interval.unwrap_or_default(),
            ]);
        }
    }

    fn tick(&mut self, counts: Counts) -> bool {
        let now = Instant::now();
        if self
            .history
            .back()
            .is_some_and(|(time, ..)| time.elapsed() < Duration::from_millis(100))
        {
            return false;
        }
        self.history
            .push_back((now, counts.received, self.submitted));
        while self.history.len() > 11 {
            self.history.pop_front();
        }
        true
    }

    pub(crate) fn status(&self) -> (String, String, String) {
        let mut fps = ("—".to_owned(), "—".to_owned());
        if let (Some(&(start, a, b)), Some(&(end, c, d))) =
            (self.history.front(), self.history.back())
        {
            let elapsed = (end - start).as_secs_f64();
            if elapsed >= 0.5 {
                fps = (
                    format!("{:.1}", (c - a) as f64 / elapsed),
                    format!("{:.1}", (d - b) as f64 / elapsed),
                );
            }
        }
        (
            fps.0,
            fps.1,
            self.interval.map_or_else(
                || "—".into(),
                |d| format!("{:.1} ms", d.as_secs_f64() * 1000.),
            ),
        )
    }
}

pub(crate) struct Live {
    source: Source,
    pub(crate) session: Option<CaptureSession>,
    pub(crate) meter: Rc<RefCell<Meter>>,
    pub(crate) displayed: Option<FrameMeta>,
    latest: Option<Arc<Sample>>,
    renderer: Option<PreviewRenderer>,
    dirty: bool,
    rendering: bool,
    pub(crate) stopping: bool,
    next: Option<Source>,
    generation: u64,
    diagnostics: bool,
    stop_started: Option<Instant>,
}

impl Drop for Live {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            session.stop();
            *EXIT.lock().unwrap() = Some(session);
        }
    }
}

impl Live {
    pub(crate) fn label(&self) -> String {
        let state = if self.stopping {
            "Stopping"
        } else if self.displayed.is_none() {
            "Starting"
        } else {
            "Live"
        };
        let source = match self.source {
            Source::Screen => "Display / window",
            Source::Camera => "Camera",
            Source::Pattern => "Test pattern",
            Source::Pattern60 => "Test pattern (60 FPS)",
        };
        format!("{state} · {source}")
    }

    pub(crate) fn change_settings(&mut self) {
        self.dirty = true;
    }
}

impl Studio {
    pub(crate) fn capture(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        if self.live.is_some() {
            self.stop_live(window, cx);
            self.live.as_mut().unwrap().next = Some(source);
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        let session = match CaptureSession::start(source, generation) {
            Ok(session) => session,
            Err(error) => {
                self.error = Some(error.to_string().into());
                cx.notify();
                return;
            }
        };
        self.clear_preview(window);
        self.pending = None;
        self.error = None;
        let diagnostics = std::env::args_os()
            .skip(1)
            .any(|arg| arg == "--capture-check");
        if diagnostics {
            eprintln!("Starting {source:?}");
        }
        self.live = Some(Live {
            diagnostics,
            stop_started: None,
            source,
            session: Some(session),
            meter: Rc::default(),
            displayed: None,
            latest: None,
            renderer: None,
            dirty: false,
            rendering: false,
            stopping: false,
            next: None,
            generation,
        });
        cx.notify();
        let poll_ms = if source == Source::Pattern60 { 1 } else { 5 };
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(poll_ms))
                    .await;
                let Ok(keep) = this.update_in(cx, |studio, window, cx| {
                    studio.poll_live(generation, window, cx)
                }) else {
                    break;
                };
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn stop_live(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = &mut self.live else { return };
        live.next = None;
        if live.stopping {
            return;
        }
        live.stopping = true;
        let started = Instant::now();
        live.stop_started = Some(started);
        let diagnostics = live.diagnostics;
        if diagnostics && let Some(session) = &live.session {
            let meter = live.meter.borrow();
            eprintln!(
                "Stopping {:?} {:?} rendered={} submitted={}",
                live.source,
                session.counts(),
                meter.completed,
                meter.submitted
            );
        }
        live.latest = None;
        live.displayed = None;
        if let Some(session) = &live.session {
            session.stop();
        }
        self.generation += 1;
        self.clear_preview(window);
        if diagnostics {
            eprintln!("Cleared in {:?}", started.elapsed());
        }
        cx.notify();
    }

    fn poll_live(&mut self, generation: u64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(live) = self.live.as_mut().filter(|l| l.generation == generation) else {
            return false;
        };
        let Some(session) = &live.session else {
            return false;
        };
        if session.finished() {
            if live.rendering {
                if !live.stopping {
                    self.stop_live(window, cx);
                }
                return true;
            }
            let session = live.session.take().unwrap();
            if !live.stopping {
                self.stop_live(window, cx);
            }
            let joined = cx.background_spawn(async move { session.finish() });
            cx.spawn_in(window, async move |this, cx| {
                let result = joined.await;
                let _ = this.update_in(cx, |studio, window, cx| {
                    let next = studio.live.take().and_then(|live| {
                        if live.diagnostics
                            && let Some(started) = live.stop_started
                        {
                            eprintln!(
                                "Stopped {:?} in {:?} ({result:?})",
                                live.source,
                                started.elapsed()
                            );
                        }
                        live.next
                    });
                    if let Err(error) = result {
                        studio.error = Some(error.to_string().into());
                    } else if let Some(source) = next {
                        studio.capture(source, window, cx);
                    }
                    cx.notify();
                });
            })
            .detach();
            return false;
        }
        if live.stopping {
            return true;
        }
        if live.meter.borrow_mut().tick(session.counts()) {
            cx.notify();
        }
        if live.rendering
            || (!live.dirty
                && live
                    .displayed
                    .is_some_and(|meta| live.meter.borrow().awaiting_paint(meta, Instant::now())))
        {
            return true;
        }
        if let Some(sample) = session.take() {
            live.latest = Some(sample);
        } else if !live.dirty || live.latest.is_none() {
            return true;
        }
        let frame = live.latest.clone().unwrap();
        let meta = frame.meta;
        let controls = self.controls;
        live.dirty = false;
        live.rendering = true;
        let backend = self.backend;
        let renderer = live.renderer.take();
        let task = cx.background_spawn(async move {
            let mut renderer = match renderer {
                Some(renderer) => renderer,
                None => PreviewRenderer::new(backend)?,
            };
            let mut preview = renderer.render(frame.view(), controls.settings()?)?;
            preview.processing = meta.received.elapsed();
            Ok::<_, crate::preview::PreviewError>((renderer, preview))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |studio, window, cx| {
                let Some(live) = studio
                    .live
                    .as_mut()
                    .filter(|l| l.generation == meta.generation)
                else {
                    return;
                };
                live.rendering = false;
                if studio.generation != meta.generation || live.stopping {
                    return;
                }
                match result {
                    Ok((renderer, preview)) => {
                        live.renderer = Some(renderer);
                        live.meter.borrow_mut().completed += 1;
                        if !live.dirty {
                            if live.diagnostics && live.displayed.is_none() {
                                eprintln!(
                                    "First {:?} frame {}x{} BGRA",
                                    live.source, preview.input.0, preview.input.1
                                );
                            }
                            live.displayed = Some(meta);
                            studio.replace_preview(preview, window);
                            cx.notify();
                        }
                    }
                    Err(error) => {
                        studio.error = Some(format!("Live preview failed. {error}").into());
                        studio.stop_live(window, cx);
                    }
                }
            });
        })
        .detach();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_waits_for_first_paint_but_has_a_deadline() {
        let mut meter = Meter::default();
        let now = Instant::now();
        let meta = FrameMeta {
            generation: 1,
            sequence: 1,
            received: now,
        };
        assert!(meter.awaiting_paint(meta, now));
        assert!(!meter.awaiting_paint(meta, now + Duration::from_millis(30)));
        meter.paint(meta, Duration::ZERO);
        assert!(!meter.awaiting_paint(meta, now));
        assert!(meter.awaiting_paint(
            FrameMeta {
                sequence: 2,
                ..meta
            },
            now
        ));
    }

    #[test]
    fn repaint_and_out_of_order_frames_do_not_count() {
        let mut meter = Meter::default();
        for sequence in [1, 1, 3, 2, 3] {
            meter.paint(
                FrameMeta {
                    generation: 1,
                    sequence,
                    received: Instant::now(),
                },
                Duration::ZERO,
            );
        }
        assert_eq!(meter.submitted, 2);
        assert!(meter.interval.is_some());
    }
}
