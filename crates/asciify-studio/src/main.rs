//! ASCIIFY Studio native application.

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use std::{cell::Cell, path::PathBuf, process::ExitCode, rc::Rc};

mod live;
mod preview;
mod smoke;
mod studio;
mod ui;
mod worker;

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use studio::{Studio, bind_keys};

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next();
    let benchmark = mode.as_deref().is_some_and(|arg| arg == "--live-bench");
    let smoke_mode = benchmark || mode.as_deref().is_some_and(|arg| arg == "--smoke-test");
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
    let failed = Rc::new(Cell::new(false));
    let startup_failed = failed.clone();
    gpui_platform::application().run(move |cx: &mut App| {
        bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(680.), px(480.))),
            app_id: Some("asciify-studio".into()),
            ..Default::default()
        };
        let window_probe = probe.clone();
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title("ASCIIFY Studio");
            cx.new(|cx| Studio::new(window_probe, window, cx))
        });
        cx.spawn(async move |cx| match opened.await {
            Ok(window) => {
                cx.update(|cx| cx.activate(true));
                if let Some(probe) = probe {
                    if let Err(error) =
                        smoke::run(window, cx, probe, check_fullscreen, smoke_file, benchmark).await
                    {
                        eprintln!("Studio smoke failed: {error}");
                        startup_failed.set(true);
                    }
                    cx.update(|cx| cx.quit());
                }
            }
            Err(error) => {
                eprintln!("Could not open ASCIIFY Studio: {error:#}");
                startup_failed.set(true);
                cx.update(|cx| cx.quit());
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
