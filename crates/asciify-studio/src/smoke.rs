use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{AsyncApp, ImageId, WindowHandle, px, size};

use crate::{
    studio::{Command, Studio},
    worker::Source,
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Run {
    #[cfg(feature = "gpu-probe")]
    Handoff,
    Quick,
    Benchmark,
    Benchmark60,
    Soak60,
    Soak,
}

#[derive(Default)]
pub(crate) struct Probe {
    pub(crate) painted: Cell<Option<ImageId>>,
    #[cfg(feature = "gpu-probe")]
    pub(crate) paint_timing: Cell<Option<(Instant, Duration)>>,
    #[cfg(feature = "gpu-probe")]
    pub(crate) handoff: Cell<Option<&'static str>>,
    pub(crate) published: Cell<u32>,
}

pub(crate) async fn run(
    handle: WindowHandle<Studio>,
    cx: &mut AsyncApp,
    probe: Rc<Probe>,
    check_fullscreen: bool,
    file: Option<PathBuf>,
    benchmark: Run,
) -> Result<(), String> {
    const BURSTS: u32 = 12;

    wait_until(cx, "first bitmap paint", |cx| {
        handle
            .update(cx, |studio, _, _| did_paint(studio, &probe))
            .map_err(|error| error.to_string())
    })
    .await?;

    #[cfg(feature = "gpu-probe")]
    if benchmark == Run::Handoff {
        return crate::gpu_probe::run(handle, cx, &probe).await;
    }

    let columns = handle
        .update(cx, |studio, window, cx| {
            studio.run(Command::Columns(8), window, cx);
            studio.controls.columns
        })
        .map_err(|error| error.to_string())?;
    wait_until(cx, "painted settings change", |cx| {
        handle
            .update(cx, |studio, _, _| {
                did_paint(studio, &probe)
                    && studio
                        .preview
                        .as_ref()
                        .is_some_and(|preview| preview.grid.columns() == u32::from(columns))
            })
            .map_err(|error| error.to_string())
    })
    .await?;

    let initial_viewport = handle
        .update(cx, |_, window, _| {
            let initial = window.viewport_size();
            window.resize(size(px(930.), px(630.)));
            initial
        })
        .map_err(|error| error.to_string())?;
    wait_until(cx, "native resize", |cx| {
        handle
            .update(cx, |_, window, _| {
                window.viewport_size() != initial_viewport
            })
            .map_err(|error| error.to_string())
    })
    .await?;

    if check_fullscreen {
        for expected in [true, false] {
            handle
                .update(cx, |studio, window, cx| {
                    studio.run(Command::Fullscreen, window, cx)
                })
                .map_err(|error| error.to_string())?;
            let transition = if expected {
                "enter fullscreen"
            } else {
                "exit fullscreen"
            };
            wait_until(cx, transition, |cx| {
                handle
                    .update(cx, |_, window, _| window.is_fullscreen() == expected)
                    .map_err(|error| error.to_string())
            })
            .await?;
            // AppKit can change the style mask before the Spaces animation
            // finishes and ignore a second toggle during that transition.
            if cfg!(target_os = "macos") {
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        }
    }

    if let Some(path) = file {
        handle
            .update(cx, |studio, window, cx| {
                studio.select_file(path.clone(), window, cx)
            })
            .map_err(|error| error.to_string())?;
        wait_until(cx, "local file preview", |cx| {
            handle
                .update(cx, |studio, _, _| {
                    if let Some(error) = &studio.error {
                        return Err(error.to_string());
                    }
                    Ok(did_paint(studio, &probe)
                        && matches!(
                            &studio.displayed_source,
                            Some(Source::File { path: shown, .. }) if shown == &path,
                        ))
                })
                .map_err(|error| error.to_string())?
        })
        .await?;
        handle
            .update(cx, |studio, window, cx| {
                studio.select_file(path.join("missing-image.png"), window, cx);
            })
            .map_err(|error| error.to_string())?;
        wait_until(cx, "failed file preserves the previous preview", |cx| {
            handle
                .update(cx, |studio, _, _| {
                    studio.error.is_some()
                        && did_paint(studio, &probe)
                        && matches!(
                            &studio.displayed_source,
                            Some(Source::File { path: shown, .. }) if shown == &path,
                        )
                })
                .map_err(|error| error.to_string())
        })
        .await?;
        println!("Studio smoke passed: selected a local image and preserved it on a failed open.");
    }

    // Send a burst before returning to the UI loop. Only the last request may
    // publish a preview. The previous image should retire after the next paint.
    for burst in 1..=BURSTS {
        let phase = burst * 3;
        let before = probe.published.get();
        let old_image = handle
            .update(cx, |studio, window, cx| {
                let old_image = studio
                    .preview
                    .as_ref()
                    .map(|preview| Arc::downgrade(&preview.image));
                for phase in phase - 2..=phase {
                    studio.select_source(Source::Sample(phase), window, cx);
                }
                old_image
            })
            .map_err(|error| error.to_string())?
            .ok_or("lost the image before submitting an update")?;

        wait_until(
            cx,
            "last queued image paint and previous image release",
            |cx| {
                handle
                    .update(cx, |studio, _, _| {
                        did_paint(studio, &probe)
                            && !studio.is_rendering()
                            && studio.displayed_source == Some(Source::Sample(phase))
                            && old_image.strong_count() == 0
                    })
                    .map_err(|error| error.to_string())
            },
        )
        .await?;
        if probe.published.get() != before + 1 {
            return Err("a superseded preview was published".into());
        }
    }
    println!(
        "Studio smoke passed: native paint, settings update and resize, {BURSTS} coalesced bursts, previous images released."
    );
    if check_fullscreen {
        println!("Studio smoke passed: entered and exited native fullscreen.");
    }
    live_smoke(handle, cx, benchmark).await
}

fn did_paint(studio: &Studio, probe: &Probe) -> bool {
    studio
        .preview
        .as_ref()
        .is_some_and(|preview| probe.painted.get() == Some(preview.image.id))
}

async fn wait_until(
    cx: &mut AsyncApp,
    name: &str,
    mut ready: impl FnMut(&mut AsyncApp) -> Result<bool, String>,
) -> Result<(), String> {
    let started = Instant::now();
    loop {
        if ready(cx)? {
            return Ok(());
        }
        if started.elapsed() > Duration::from_secs(12) {
            return Err(format!("timed out waiting for {name}"));
        }
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
}

async fn live_smoke(
    handle: WindowHandle<Studio>,
    cx: &mut AsyncApp,
    benchmark: Run,
) -> Result<(), String> {
    let fast = matches!(benchmark, Run::Benchmark60 | Run::Soak60);
    let pattern = if fast {
        asciify_capture::Source::Pattern60
    } else {
        asciify_capture::Source::Pattern
    };
    let command = |cx: &mut AsyncApp, command| {
        handle
            .update(cx, |studio, window, cx| studio.run(command, window, cx))
            .map_err(|e| e.to_string())
    };
    command(cx, Command::Reset)?;
    command(cx, Command::Capture(pattern))?;
    for pass in 0..2 {
        wait_until(cx, "distinct live submissions", |cx| {
            handle
                .update(cx, |s, _, _| {
                    s.live.as_ref().is_some_and(|l| {
                        !l.stopping
                            && l.meter.borrow().submitted >= 3
                            && l.displayed.is_some_and(|m| m.generation == s.generation)
                    }) && s.preview.as_ref().is_some_and(|p| {
                        p.input == (1920, 1080) && p.grid.columns() == 160 && p.grid.rows() == 45
                    })
                })
                .map_err(|e| e.to_string())
        })
        .await?;
        if pass == 0 {
            command(cx, Command::Capture(pattern))?;
        }
    }
    let started = Instant::now();
    if benchmark != Run::Quick {
        let backend = handle
            .update(cx, |s, _, _| s.backend)
            .map_err(|e| e.to_string())?;
        println!("Requested backend {backend:?}, source {pattern:?}");
        cx.background_executor()
            .timer(Duration::from_secs(10))
            .await;
        measure(handle, cx, fast).await?;
        if matches!(benchmark, Run::Soak | Run::Soak60) {
            soak(handle, cx, started, pattern).await?;
        }
    }
    command(cx, Command::Columns(-8))?;
    wait_until(cx, "live settings", |cx| {
        handle
            .update(cx, |s, _, _| {
                s.preview.as_ref().is_some_and(|p| p.grid.columns() == 152)
            })
            .map_err(|e| e.to_string())
    })
    .await?;
    let start = Instant::now();
    command(cx, Command::Stop)?;
    if handle
        .update(cx, |s, _, _| s.preview.is_some())
        .map_err(|e| e.to_string())?
    {
        return Err("stop did not clear preview".into());
    }
    let clear = start.elapsed();
    wait_until(cx, "capture teardown", |cx| {
        handle
            .update(cx, |s, _, _| s.live.is_none() && s.preview.is_none())
            .map_err(|e| e.to_string())
    })
    .await?;
    println!(
        "Live smoke passed: switch, settings, clear {clear:?}, stopped {:?}",
        start.elapsed()
    );
    command(cx, Command::Capture(pattern))?;
    command(cx, Command::Sample)?;
    wait_until(cx, "return to static source", |cx| {
        handle
            .update(cx, |s, _, _| {
                s.live.is_none() && s.displayed_source == Some(Source::default())
            })
            .map_err(|e| e.to_string())
    })
    .await
}

async fn measure(
    handle: WindowHandle<Studio>,
    cx: &mut AsyncApp,
    fast: bool,
) -> Result<(), String> {
    let generation = handle
        .update(cx, |s, _, _| s.generation)
        .map_err(|e| e.to_string())?;
    let snapshot = |cx: &mut AsyncApp, reset: bool| {
        handle
            .update(cx, |studio, window, _| {
                let live = studio.live.as_ref()?;
                if studio.generation != generation
                    || studio.preview.as_ref()?.backend != studio.backend
                    || live.stopping
                    || studio.controls != crate::worker::Controls::default()
                {
                    return None;
                }
                let counts = live.session.as_ref()?.counts();
                let mut meter = live.meter.borrow_mut();
                let timings = if reset {
                    meter
                        .timings
                        .replace(Vec::with_capacity(crate::live::TIMING_CAPACITY))
                } else {
                    None
                };
                Some((
                    counts.received,
                    counts.replaced + counts.saturated,
                    meter.completed,
                    meter.submitted,
                    timings,
                    window.is_visible(),
                ))
            })
            .map_err(|e| e.to_string())?
            .ok_or("live benchmark interrupted or backend changed".to_owned())
    };
    let mut before = snapshot(cx, true)?;
    let mut passed = true;
    for sample in 1..=3 {
        let start = Instant::now();
        let mut prev = before.3;
        let mut windows = Vec::new();
        let mut hidden = Vec::new();
        for second in 1..=60 {
            let delay = Duration::from_secs(second).saturating_sub(start.elapsed());
            cx.background_executor().timer(delay).await;
            let after = snapshot(cx, second == 60)?;
            windows.push(after.3 - prev);
            if !after.5 {
                hidden.push(second);
            }
            prev = after.3;
            if second == 60 {
                let elapsed = start.elapsed().as_secs_f64();
                let timings = after.4.as_ref().ok_or("measurement session changed")?;
                let submitted = after.3 - before.3;
                let received = after.0 - before.0;
                if timings.is_empty() || timings.len() as u64 != submitted || received == 0 {
                    return Err("missing live timings".into());
                }
                println!(
                    "sample {sample} received={} dropped={} rendered={} submitted={} fps={:.2} per_second={windows:?} hidden_at={hidden:?}",
                    after.0 - before.0,
                    after.1 - before.1,
                    after.2 - before.2,
                    after.3 - before.3,
                    (after.3 - before.3) as f64 / elapsed
                );
                for (i, label) in ["processing", "submission", "interval"].iter().enumerate() {
                    let mut sorted = timings.iter().map(|row| row[i]).collect::<Vec<_>>();
                    sorted.sort_unstable();
                    let percentiles =
                        [50, 95, 99].map(|p| sorted[(sorted.len() * p).div_ceil(100) - 1]);
                    let ms = percentiles.map(|time| time.as_secs_f64() * 1000.);
                    println!("{label} p50/p95/p99 ms {ms:.2?}");
                    if fast && i == 2 {
                        let missed = received.saturating_sub(submitted).max(after.1 - before.1);
                        let qualifies = hidden.is_empty()
                            && qualifies_60(
                                submitted as f64 / elapsed,
                                percentiles[1],
                                missed,
                                received,
                            );
                        println!("missed={missed} sample_passed={qualifies}");
                        passed &= qualifies;
                    }
                }
                before = after;
            }
        }
    }
    if fast {
        println!("60 FPS reference thresholds passed={passed}");
    }
    Ok(())
}

fn qualifies_60(fps: f64, interval: Duration, missed: u64, received: u64) -> bool {
    fps >= 59.0 && interval.as_secs_f64() <= 1.25 / 60.0 && missed * 50 < received
}

async fn soak(
    handle: WindowHandle<Studio>,
    cx: &mut AsyncApp,
    start: Instant,
    pattern: asciify_capture::Source,
) -> Result<(), String> {
    // Keep the first three samples comparable, then stress lifecycle transitions.
    for step in 4..=10 {
        let delay = Duration::from_secs(step * 60).saturating_sub(start.elapsed());
        cx.background_executor().timer(delay).await;
        handle
            .update(cx, |studio, window, cx| {
                let live = studio.live.as_ref().ok_or("session ended during soak")?;
                let counts = live.session.as_ref().ok_or("missing producer")?.counts();
                let submitted = live.meter.borrow().submitted;
                println!(
                    "minute={step} {counts:?} submitted={submitted} visible={}",
                    window.is_visible()
                );
                if studio
                    .preview
                    .as_ref()
                    .is_none_or(|p| p.backend != studio.backend)
                {
                    return Err("backend changed during soak");
                }
                if counts.received < 2 {
                    return Err("source failed to restart");
                }
                let width = if step % 2 == 0 { 1040. } else { 930. };
                window.resize(size(px(width), px(630.)));
                studio.run(Command::Invert, window, cx);
                studio.run(Command::Sample, window, cx);
                Ok(())
            })
            .map_err(|e| e.to_string())??;
        wait_until(cx, "soak static switch", |cx| {
            handle
                .update(cx, |s, _, _| {
                    s.live.is_none() && s.displayed_source == Some(Source::default())
                })
                .map_err(|e| e.to_string())
        })
        .await?;
        handle
            .update(cx, |s, window, cx| {
                s.run(Command::Capture(pattern), window, cx);
            })
            .map_err(|e| e.to_string())?;
        wait_until(cx, "soak restart", |cx| {
            handle
                .update(cx, |s, _, _| {
                    s.live
                        .as_ref()
                        .and_then(|l| l.displayed)
                        .is_some_and(|meta| meta.generation == s.generation && meta.sequence > 1)
                })
                .map_err(|e| e.to_string())
        })
        .await?;
    }
    println!("Ten-minute soak passed in {:?}", start.elapsed());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_include_pacing_and_end_to_end_drops() {
        let interval = Duration::from_micros(20_833);
        assert!(qualifies_60(59.0, interval, 71, 3600));
        assert!(!qualifies_60(58.99, interval, 0, 3600));
        assert!(!qualifies_60(
            60.0,
            interval + Duration::from_micros(1),
            0,
            3600
        ));
        assert!(!qualifies_60(60.0, interval, 72, 3600));
    }
}
