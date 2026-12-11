//! ASCIIFY Studio native application.

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use std::{cell::Cell, process::ExitCode, rc::Rc};

mod preview;

use asciify_core::RenderSettings;
use gpui::{
    App, AppContext, Bounds, Context, ObjectFit, ParentElement, Render, Styled, StyledImage,
    Window, WindowBounds, WindowOptions, div, img, px, rgb, size,
};
use preview::{Preview, PreviewError, PreviewRenderer, orbital_sample};

struct Studio {
    preview: Option<Preview>,
    error: Option<String>,
}

impl Studio {
    fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let job = cx.background_spawn(async {
            let frame = orbital_sample(0)?;
            PreviewRenderer::new()?.render(&frame, RenderSettings::default())
        });
        cx.spawn_in(window, async move |this, cx| {
            let result: Result<Preview, PreviewError> = job.await;
            let _ = this.update_in(cx, |studio, _, cx| {
                match result {
                    Ok(preview) => studio.preview = Some(preview),
                    Err(error) => studio.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        Self {
            preview: None,
            error: None,
        }
    }
}

impl Render for Studio {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        let workspace = div()
            .size_full()
            .flex()
            .flex_col()
            .p_4()
            .gap_3()
            .bg(rgb(0x15181c))
            .text_color(rgb(0xe3e7ec));
        if let Some(preview) = &self.preview {
            workspace
                .child(
                    div().flex_1().min_h_0().bg(rgb(0x000000)).child(
                        img(preview.image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
                )
                .child(format!(
                    "Orbital sample   |   {} × {} source   |   {} × {} grid   |   {:.2} ms CPU",
                    preview.input.0,
                    preview.input.1,
                    preview.grid.columns(),
                    preview.grid.rows(),
                    preview.processing.as_secs_f64() * 1000.0
                ))
        } else {
            workspace.child(
                self.error
                    .clone()
                    .unwrap_or_else(|| "Rendering the sample…".into()),
            )
        }
    }
}

fn main() -> ExitCode {
    let failed = Rc::new(Cell::new(false));
    let startup_failed = failed.clone();
    gpui_platform::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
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
