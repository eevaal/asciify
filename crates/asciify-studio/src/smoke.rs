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
    Ok(())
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
