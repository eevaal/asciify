//! ASCIIFY Studio native application.

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use std::{cell::Cell, process::ExitCode, rc::Rc};

mod preview;
mod studio;
mod ui;
mod worker;

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use studio::{Studio, bind_keys};

fn main() -> ExitCode {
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
        let opened = cx.open_window(options, |window, cx| {
            window.set_window_title("ASCIIFY Studio");
            cx.new(|cx| Studio::new(window, cx))
        });
        cx.spawn(async move |cx| {
            let result = opened.await;
            cx.update(|cx| match result {
                Ok(_) => cx.activate(true),
                Err(error) => {
                    eprintln!("Could not open ASCIIFY Studio: {error:#}");
                    startup_failed.set(true);
                    cx.quit();
                }
            });
        })
        .detach();
    });
    if failed.get() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
