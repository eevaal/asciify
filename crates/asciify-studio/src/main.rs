//! ASCIIFY Studio native application.

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions), not(feature = "gpu")),
    windows_subsystem = "windows"
)]

use std::{cell::Cell, path::PathBuf, process::ExitCode, rc::Rc};

#[cfg(feature = "gpu-probe")]
mod gpu_probe;
mod live;
mod preview;
mod smoke;
mod studio;
mod ui;
mod worker;

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use studio::{Studio, bind_keys};

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1).peekable();
    let backend = match args.peek().and_then(|arg| arg.to_str()) {
        Some("--gpu-cells" | "--gpu-bitmap") => {
            #[cfg(feature = "gpu")]
            {
                use asciify_renderer::handoff::Path;
                let path = if args.next().is_some_and(|arg| arg == "--gpu-cells") {
                    Path::Cells
                } else {
                    Path::Bitmap
                };
                asciify_renderer::Backend::Gpu(path)
            }
            #[cfg(not(feature = "gpu"))]
            {
                eprintln!("Rebuild Studio with --features gpu to request acceleration.");
                return ExitCode::FAILURE;
            }
        }
        _ => asciify_renderer::Backend::Cpu,
    };
    let mode = args.next();
    let benchmark = match mode.as_deref().and_then(|arg| arg.to_str()) {
        #[cfg(feature = "gpu-probe")]
        Some("--gpu-handoff") => Some(smoke::Run::Handoff),
        #[cfg(not(feature = "gpu-probe"))]
        Some("--gpu-handoff") => {
            eprintln!("Rebuild Studio with --features gpu-probe to run --gpu-handoff.");
            return ExitCode::FAILURE;
        }
        Some("--bench-60") => Some(smoke::Run::Benchmark60),
        Some("--soak-60") => Some(smoke::Run::Soak60),
        Some("--live-bench") => Some(smoke::Run::Benchmark),
        Some("--live-soak") => Some(smoke::Run::Soak),
        Some("--smoke-test") => Some(smoke::Run::Quick),
        _ => None,
    };
    let smoke_mode = benchmark.is_some();
    let first_option = if smoke_mode { args.next() } else { None };
    let check_fullscreen = first_option
        .as_deref()
        .is_some_and(|argument| argument == "--fullscreen");
    let smoke_file = if check_fullscreen {
        args.next()
    } else {
        first_option
    }
    .map(PathBuf::from);
    let probe = smoke_mode.then(|| Rc::new(smoke::Probe::default()));
    // Closing a test window before the final assertion is a failed run.
    let failed = Rc::new(Cell::new(smoke_mode));
    let startup_failed = failed.clone();
    gpui_platform::application().run(move |cx: &mut App| {
        bind_keys(cx);
        let interrupted = startup_failed.clone();
        cx.on_window_closed(move |cx, _| {
            if cx.windows().is_empty() {
                let failed = interrupted.get();
                let join = cx.background_spawn(async { live::join_on_exit() });
                cx.spawn(async move |cx| {
                    join.await;
                    if failed {
                        // AppKit termination can exit successfully without returning to main.
                        std::process::exit(1);
                    }
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        let mut options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(680.), px(480.))),
            app_id: Some("asciify-studio".into()),
            ..Default::default()
        };
        // Visible previews can be inactive during capture. Keep platform
        // low-power and thermal limits intact.
        if backend != asciify_renderer::Backend::Cpu
            || matches!(
                benchmark,
                Some(smoke::Run::Benchmark60 | smoke::Run::Soak60)
            )
        {
            options.inactive_frame_interval = None;
        }
        let window_probe = probe.clone();
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title(match benchmark {
                Some(smoke::Run::Soak | smoke::Run::Soak60) => "ASCIIFY · 10-minute automated test",
                Some(_) => "ASCIIFY · Automated test",
                None => "ASCIIFY Studio",
            });
            cx.new(|cx| Studio::new(window_probe, backend, window, cx))
        });
        cx.spawn(async move |cx| match opened.await {
            Ok(window) => {
                cx.update(|cx| cx.activate(true));
                if let (Some(probe), Some(benchmark)) = (probe, benchmark) {
                    if let Err(error) =
                        smoke::run(window, cx, probe, check_fullscreen, smoke_file, benchmark).await
                    {
                        eprintln!("Studio smoke failed: {error}");
                        std::process::exit(1);
                    } else {
                        startup_failed.set(false);
                    }
                    cx.update(|cx| cx.quit());
                }
            }
            Err(error) => {
                eprintln!("Could not open ASCIIFY Studio: {error:#}");
                std::process::exit(1);
            }
        })
        .detach();
    });
    live::join_on_exit();
    if failed.get() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
