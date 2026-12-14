use asciify_capture::Source;
use asciify_core::Ink;
use gpui::{
    Context, Corners, Div, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    Render, Role, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, canvas, div,
    px, rgb,
};

use crate::studio::{
    Command, FocusBackward, FocusForward, LeaveFullscreen, OpenImage, Studio, ToggleFullscreen,
};

const ROOT: u32 = 0x12161d;
const PANEL: u32 = 0x1a2029;
const CONTROL: u32 = 0x232b36;
const BORDER: u32 = 0x333e4b;
const TEXT: u32 = 0xe9edf3;
const MUTED: u32 = 0xa2afbd;
const ACCENT: u32 = 0xd8f88d;
const ACCENT_INK: u32 = 0x19220f;

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "gpu-probe")]
        if let Some(label) = self.probe.as_ref().and_then(|p| p.handoff.get()) {
            return div()
                .id("handoff-probe")
                .size_full()
                .flex()
                .flex_col()
                .bg(rgb(ROOT))
                .text_color(rgb(TEXT))
                .p_5()
                .gap_3()
                .child(label)
                .child(self.canvas().flex_1());
        }
        let fullscreen = window.is_fullscreen();
        let root = div()
            .id("studio")
            .track_focus(&self.focus)
            .key_context("Studio")
            .on_action(
                cx.listener(|this, _: &OpenImage, window, cx| this.run(Command::Open, window, cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleFullscreen, window, cx| {
                this.run(Command::Fullscreen, window, cx)
            }))
            .on_action(cx.listener(|this, _: &LeaveFullscreen, window, cx| {
                if window.is_fullscreen() {
                    this.run(Command::Fullscreen, window, cx);
                }
            }))
            .on_action(|_: &FocusForward, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusBackward, window, cx| window.focus_prev(cx))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(ROOT))
            .text_color(rgb(TEXT))
            .text_sm()
            .child(self.toolbar(fullscreen, cx));
        if fullscreen {
            return root
                .children(
                    self.error
                        .as_ref()
                        .map(|message| error_banner(message.clone())),
                )
                .child(self.canvas().flex_1());
        }
        root.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .p_5()
                        .gap_3()
                        .child(self.source_bar(cx))
                        .children(
                            self.error
                                .as_ref()
                                .map(|message| error_banner(message.clone())),
                        )
                        .child(self.canvas().flex_1()),
                )
                .child(self.inspector(cx)),
        )
        .child(self.status())
    }
}

impl Studio {
    fn toolbar(&self, fullscreen: bool, cx: &Context<Self>) -> Div {
        div()
            .h(px(62.))
            .flex_shrink_0()
            .px_5()
            .flex()
            .items_center()
            .justify_between()
            .bg(rgb(PANEL))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(ACCENT))
                            .child("ASCIIFY"),
                    )
                    .child(div().text_color(rgb(MUTED)).child("Studio")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .children(self.live.as_ref().map(|live| {
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .text_color(rgb(ACCENT))
                            .children(fullscreen.then(|| live.label()))
                            .children(
                                (!live.stopping)
                                    .then(|| button("stop", "Stop", Command::Stop, true, cx)),
                            )
                    }))
                    .child(button(
                        "fullscreen",
                        if fullscreen {
                            "Exit fullscreen"
                        } else {
                            "Fullscreen"
                        },
                        Command::Fullscreen,
                        false,
                        cx,
                    ))
                    .children((!fullscreen).then(|| {
                        button(
                            "open-image",
                            if self.picking {
                                "Opening…"
                            } else {
                                "Open image…"
                            },
                            Command::Open,
                            true,
                            cx,
                        )
                    })),
            )
    }

    fn source_bar(&self, cx: &Context<Self>) -> Div {
        let source: SharedString = if let Some(live) = &self.live {
            live.label().into()
        } else {
            self.displayed_source
                .as_ref()
                .map_or_else(|| "No image".into(), |source| source.label().into())
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .h_8()
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .min_w_0()
                    .child(div().text_color(rgb(MUTED)).child("Source"))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(source),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .flex_shrink_0()
                    .children(
                        self.is_rendering()
                            .then(|| div().text_color(rgb(MUTED)).child("Rendering…")),
                    )
                    .child(button("sample", "Use sample", Command::Sample, false, cx)),
            )
    }

    fn canvas(&self) -> Div {
        let paper = if self
            .preview
            .as_ref()
            .is_some_and(|p| p.ink == Ink::DarkOnLight)
        {
            0xffffff
        } else {
            0x000000
        };
        div()
            .flex()
            .items_center()
            .justify_center()
            .min_h_0()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(paper))
            .child(match &self.preview {
                Some(preview) => {
                    let image = preview.image.clone();
                    let probe = self.probe.clone();
                    let live = self.live.as_ref().and_then(|l| {
                        l.displayed
                            .map(|meta| (l.meter.clone(), meta, preview.processing))
                    });
                    div()
                        .id("ascii-preview")
                        .role(Role::Image)
                        .aria_label("ASCII preview")
                        .size_full()
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, (), window, _| {
                                    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
                                        return;
                                    }
                                    let fitted =
                                        ObjectFit::Contain.get_bounds(bounds, image.size(0));
                                    let id = image.id;
                                    #[cfg(feature = "gpu-probe")]
                                    let started = probe.as_ref().map(|_| std::time::Instant::now());
                                    match window.paint_image(
                                        bounds,
                                        fitted,
                                        Corners::default(),
                                        image,
                                        0,
                                        false,
                                    ) {
                                        Ok(()) => {
                                            if let Some((meter, meta, processing)) = live {
                                                meter.borrow_mut().paint(meta, processing);
                                            }
                                            if let Some(probe) = probe
                                                && probe.painted.replace(Some(id)) != Some(id)
                                            {
                                                #[cfg(feature = "gpu-probe")]
                                                if let Some(started) = started {
                                                    let end = std::time::Instant::now();
                                                    probe
                                                        .paint_timing
                                                        .set(Some((end, end - started)));
                                                }
                                            }
                                        }
                                        Err(error) => {
                                            eprintln!("Could not paint the preview: {error:#}")
                                        }
                                    }
                                },
                            )
                            .size_full(),
                        )
                        .into_any_element()
                }
                None => div()
                    .text_color(rgb(MUTED))
                    .child(if self.live.is_some() {
                        "Waiting for capture…"
                    } else if self.is_rendering() {
                        "Preparing preview…"
                    } else {
                        "Open a PNG or JPEG to preview it."
                    })
                    .into_any_element(),
            })
    }

    fn inspector(&self, cx: &Context<Self>) -> Stateful<Div> {
        let controls = self.controls;
        div()
            .id("render-settings")
            .w(px(272.))
            .flex_shrink_0()
            .border_l_1()
            .border_color(rgb(BORDER))
            .bg(rgb(PANEL))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p_5()
                    .gap_5()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("Live source"))
                            .child(button(
                                "screen",
                                "Display or window…",
                                Command::Capture(Source::Screen),
                                false,
                                cx,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        button(
                                            "camera",
                                            "Camera…",
                                            Command::Capture(Source::Camera),
                                            false,
                                            cx,
                                        )
                                        .flex_1(),
                                    )
                                    .child(
                                        button(
                                            "pattern",
                                            "Test pattern",
                                            Command::Capture(
                                                if self.backend == asciify_renderer::Backend::Cpu {
                                                    Source::Pattern
                                                } else {
                                                    Source::Pattern60
                                                },
                                            ),
                                            false,
                                            cx,
                                        )
                                        .flex_1(),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Render settings"),
                            )
                            .child(button("reset", "Reset", Command::Reset, false, cx)),
                    )
                    .child(stepper(
                        "Columns",
                        controls.columns.to_string(),
                        "columns",
                        Command::Columns(-8),
                        Command::Columns(8),
                        cx,
                    ))
                    .child(stepper(
                        "Brightness",
                        format!("{:+}%", controls.brightness),
                        "brightness",
                        Command::Brightness(-5),
                        Command::Brightness(5),
                        cx,
                    ))
                    .child(stepper(
                        "Contrast",
                        format!("{:.2}", f32::from(controls.contrast) / 100.),
                        "contrast",
                        Command::Contrast(-5),
                        Command::Contrast(5),
                        cx,
                    ))
                    .child(stepper(
                        "Gamma",
                        format!("{:.2}", f32::from(controls.gamma) / 100.),
                        "gamma",
                        Command::Gamma(-5),
                        Command::Gamma(5),
                        cx,
                    ))
                    .child(
                        div().flex().flex_col().gap_2().child("Ink").child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    button(
                                        "light-ink",
                                        "Light",
                                        Command::Ink(Ink::LightOnDark),
                                        controls.ink == Ink::LightOnDark,
                                        cx,
                                    )
                                    .flex_1(),
                                )
                                .child(
                                    button(
                                        "dark-ink",
                                        "Dark",
                                        Command::Ink(Ink::DarkOnLight),
                                        controls.ink == Ink::DarkOnLight,
                                        cx,
                                    )
                                    .flex_1(),
                                ),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child("Invert tone")
                            .child(
                                button(
                                    "invert",
                                    if controls.inverted { "On" } else { "Off" },
                                    Command::Invert,
                                    controls.inverted,
                                    cx,
                                )
                                .aria_label("Invert tone"),
                            ),
                    ),
            )
    }

    fn status(&self) -> Div {
        let (capture, render, interval) = self.live.as_ref().map_or_else(
            || ("N/A".into(), "N/A".into(), "N/A".into()),
            |live| live.meter.borrow().status(),
        );
        let drops = self
            .live
            .as_ref()
            .and_then(|live| live.session.as_ref())
            .map(|session| {
                let counts = session.counts();
                metric("Dropped", (counts.replaced + counts.saturated).to_string())
            });
        let (input, grid, processing, backend) = self.preview.as_ref().map_or_else(
            || ("—".into(), "—".into(), "—".into(), "—"),
            |preview| {
                (
                    format!("{} × {}", preview.input.0, preview.input.1),
                    format!("{} × {}", preview.grid.columns(), preview.grid.rows()),
                    format!("{:.2} ms", preview.processing.as_secs_f64() * 1_000.0),
                    preview.backend.label(),
                )
            },
        );
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_4()
            .gap_y_1()
            .px_5()
            .py_3()
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgb(BORDER))
            .bg(rgb(PANEL))
            .text_xs()
            .child(metric("Engine", backend))
            .child(metric("Input", input))
            .child(metric("Grid", grid))
            .child(metric("Processing", processing))
            .child(metric("Capture FPS", capture))
            .child(metric("Render FPS", render))
            .child(metric("Frame time", interval))
            .children(drops)
    }
}

fn error_banner(message: SharedString) -> Div {
    div()
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(0x392329))
        .text_color(rgb(0xffc0b9))
        .child(message)
}

fn metric(label: &'static str, value: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .gap_1()
        .child(div().text_color(rgb(MUTED)).child(label))
        .child(value.into())
}

fn stepper(
    label: &'static str,
    value: String,
    id: &'static str,
    lower: Command,
    higher: Command,
    cx: &Context<Studio>,
) -> Div {
    div().flex().flex_col().gap_2().child(label).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_1()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(ROOT))
            .child(
                button(format!("{id}-down"), "−", lower, false, cx)
                    .aria_label(format!("Decrease {label}")),
            )
            .child(div().px_3().child(value))
            .child(
                button(format!("{id}-up"), "+", higher, false, cx)
                    .aria_label(format!("Increase {label}")),
            ),
    )
}

fn button(
    id: impl Into<SharedString>,
    label: &'static str,
    command: Command,
    active: bool,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let id = id.into();
    let (base, hover, ink) = if active {
        (ACCENT, 0xe5ffa8, ACCENT_INK)
    } else {
        (CONTROL, 0x303b48, TEXT)
    };
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .h_8()
        .min_w(px(32.))
        .px_3()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .rounded_md()
        .border_1()
        .border_color(rgb(base))
        .bg(rgb(base))
        .text_color(rgb(ink))
        .cursor_pointer()
        .hover(move |style| style.bg(rgb(hover)))
        .focus_visible(|style| style.border_color(rgb(0x88baff)))
        .on_click(cx.listener(move |studio, _, window, cx| studio.run(command, window, cx)))
        .child(label)
}
