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

#[derive(Default)]
pub(crate) struct Probe {
    pub(crate) painted: Cell<Option<ImageId>>,
    pub(crate) published: Cell<u32>,
}

pub(crate) async fn run(
    handle: WindowHandle<Studio>,
    cx: &mut AsyncApp,
    probe: Rc<Probe>,
    check_fullscreen: bool,
    file: Option<PathBuf>,
    benchmark: bool,
) -> Result<(), String> {
    const BURSTS: u32 = 12;

    wait_until(cx, "first bitmap paint", |cx| {
        handle
            .update(cx, |studio, _, _| did_paint(studio, &probe))
            .map_err(|error| error.to_string())
    })
    .await?;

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
            wait_until(cx, "native fullscreen change", |cx| {
                handle
                    .update(cx, |_, window, _| window.is_fullscreen() == expected)
                    .map_err(|error| error.to_string())
            })
            .await?;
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
    benchmark: bool,
) -> Result<(), String> {
    use asciify_capture::Source::Pattern;
    let command = |cx: &mut AsyncApp, command| {
        handle
            .update(cx, |studio, window, cx| studio.run(command, window, cx))
            .map_err(|e| e.to_string())
    };
    command(cx, Command::Reset)?;
    command(cx, Command::Capture(Pattern))?;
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
            command(cx, Command::Capture(Pattern))?;
        }
    }
    if benchmark {
        cx.background_executor()
            .timer(Duration::from_secs(10))
            .await;
        measure(handle, cx).await?;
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
    command(cx, Command::Capture(Pattern))?;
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

async fn measure(handle: WindowHandle<Studio>, cx: &mut AsyncApp) -> Result<(), String> {
    let generation = handle
        .update(cx, |s, _, _| s.generation)
        .map_err(|e| e.to_string())?;
    let snapshot = |cx: &mut AsyncApp, reset: bool| {
        handle
            .update(cx, |studio, _, _| {
                let live = studio.live.as_ref()?;
                if studio.generation != generation
                    || live.stopping
                    || studio.controls != crate::worker::Controls::default()
                {
                    return None;
                }
                let counts = live.session.as_ref()?.counts();
                let mut meter = live.meter.borrow_mut();
                let timings = if reset {
                    meter.timings.replace(Vec::with_capacity(2048))
                } else {
                    None
                };
                Some((
                    counts.received,
                    counts.replaced + counts.saturated,
                    meter.completed,
                    meter.submitted,
                    timings,
                ))
            })
            .map_err(|e| e.to_string())?
            .ok_or("live benchmark interrupted".to_owned())
    };
    let mut before = snapshot(cx, true)?;
    for sample in 1..=3 {
        let start = Instant::now();
        let mut prev = before.3;
        let mut windows = Vec::new();
        for second in 1..=60 {
            let delay = Duration::from_secs(second).saturating_sub(start.elapsed());
            cx.background_executor().timer(delay).await;
            let after = snapshot(cx, second == 60)?;
            windows.push(after.3 - prev);
            prev = after.3;
            if second == 60 {
                let elapsed = start.elapsed().as_secs_f64();
                let timings = after.4.as_ref().ok_or("measurement session changed")?;
                if timings.is_empty() {
                    return Err("no live paints".into());
                }
                println!(
                    "sample {sample} received={} dropped={} rendered={} submitted={} fps={:.2} per_second={windows:?}",
                    after.0 - before.0,
                    after.1 - before.1,
                    after.2 - before.2,
                    after.3 - before.3,
                    (after.3 - before.3) as f64 / elapsed
                );
                for (i, label) in ["processing", "submission", "interval"].iter().enumerate() {
                    let mut sorted = timings.iter().map(|row| row[i]).collect::<Vec<_>>();
                    sorted.sort_unstable();
                    let ms = [50, 95, 99].map(|p| {
                        sorted[(sorted.len() * p).div_ceil(100) - 1].as_secs_f64() * 1000.
                    });
                    println!("{label} p50/p95/p99 ms {ms:.2?}");
                }
                before = after;
            }
        }
    }
    Ok(())
}
