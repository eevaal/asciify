use std::{path::PathBuf, rc::Rc, sync::Arc};

use asciify_core::Ink;
use gpui::{
    App, AppContext, Context, FocusHandle, KeyBinding, PathPromptOptions, RenderImage,
    SharedString, Window, actions,
};

use crate::{
    preview::Preview,
    smoke::Probe,
    worker::{Controls, Request, Source, Worker},
};

actions!(
    studio,
    [
        OpenImage,
        ToggleFullscreen,
        LeaveFullscreen,
        FocusForward,
        FocusBackward
    ]
);

pub(crate) fn bind_keys(cx: &mut App) {
    let open = if cfg!(target_os = "macos") {
        "cmd-o"
    } else {
        "ctrl-o"
    };
    cx.bind_keys([
        KeyBinding::new(open, OpenImage, Some("Studio")),
        KeyBinding::new("f11", ToggleFullscreen, Some("Studio")),
        KeyBinding::new("escape", LeaveFullscreen, Some("Studio")),
        KeyBinding::new("tab", FocusForward, Some("Studio")),
        KeyBinding::new("shift-tab", FocusBackward, Some("Studio")),
    ]);
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Open,
    Sample,
    Capture(asciify_capture::Source),
    Stop,
    Fullscreen,
    Reset,
    Columns(i16),
    Brightness(i16),
    Contrast(i16),
    Gamma(i16),
    Ink(Ink),
    Invert,
}

pub(crate) struct Studio {
    pub(crate) backend: asciify_renderer::Backend,
    pub(crate) focus: FocusHandle,
    pub(crate) controls: Controls,
    pub(crate) preview: Option<Preview>,
    pub(crate) displayed_source: Option<Source>,
    pub(crate) error: Option<SharedString>,
    pub(crate) picking: bool,
    pub(crate) probe: Option<Rc<Probe>>,
    source: Source,
    source_version: u64,
    pub(crate) pending: Option<Request>,
    pub(crate) live: Option<crate::live::Live>,
    pub(crate) generation: u64,
    worker: Option<Worker>,
}

impl Studio {
    pub(crate) fn new(
        probe: Option<Rc<Probe>>,
        backend: asciify_renderer::Backend,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe_window_bounds(window, |_, _, cx| cx.notify())
            .detach();
        cx.on_app_quit(|studio, cx| {
            let session = studio.live.as_mut().and_then(|live| live.session.take());
            if let Some(session) = &session {
                session.stop();
            }
            cx.background_spawn(async move {
                if let Some(session) = session {
                    let _ = session.finish();
                }
            })
        })
        .detach();
        let mut studio = Self {
            backend,
            focus,
            controls: Controls::default(),
            preview: None,
            displayed_source: None,
            error: None,
            picking: false,
            probe,
            source: Source::default(),
            source_version: 0,
            pending: None,
            live: None,
            generation: 0,
            worker: Some(Worker::new(backend)),
        };
        studio.refresh(window, cx);
        studio
    }

    pub(crate) fn is_rendering(&self) -> bool {
        self.worker.is_none()
    }

    pub(crate) fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.controls;
        match command {
            Command::Capture(source) => return self.capture(source, window, cx),
            Command::Stop => return self.stop_live(window, cx),
            Command::Open => {
                self.open_file(window, cx);
                return;
            }
            Command::Sample => {
                self.select_source(Source::default(), window, cx);
                return;
            }
            Command::Fullscreen => {
                window.toggle_fullscreen();
                cx.notify();
                return;
            }
            Command::Reset => self.controls = Controls::default(),
            Command::Columns(delta) => {
                self.controls.columns = self
                    .controls
                    .columns
                    .saturating_add_signed(delta)
                    .clamp(16, 320);
            }
            Command::Brightness(delta) => {
                self.controls.brightness = (self.controls.brightness + delta).clamp(-100, 100);
            }
            Command::Contrast(delta) => {
                self.controls.contrast = (self.controls.contrast + delta).clamp(0, 400);
            }
            Command::Gamma(delta) => {
                self.controls.gamma = (self.controls.gamma + delta).clamp(10, 300);
            }
            Command::Ink(ink) => self.controls.ink = ink,
            Command::Invert => self.controls.inverted = !self.controls.inverted,
        }
        if before != self.controls {
            if let Some(live) = self.live.as_mut().filter(|live| !live.stopping) {
                live.change_settings();
                cx.notify();
                return;
            }
            self.refresh(window, cx);
        }
    }

    fn open_file(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        cx.notify();
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open a PNG or JPEG image".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let selection = prompt.await;
            let _ = this.update_in(cx, |studio, window, cx| {
                studio.picking = false;
                match selection {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            studio.select_file(path, window, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(_)) | Err(_) => {
                        studio.error =
                            Some("The file picker could not be opened. Try again.".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn select_file(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.source_version = self.source_version.wrapping_add(1);
        self.select_source(
            Source::File {
                path,
                version: self.source_version,
            },
            window,
            cx,
        );
    }

    pub(crate) fn select_source(
        &mut self,
        source: Source,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_live(window, cx);
        self.source = source;
        self.refresh(window, cx);
    }

    fn refresh(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.error = None;
        self.pending = Some(Request {
            source: self.source.clone(),
            controls: self.controls,
        });
        self.start_next(window, cx);
        cx.notify();
    }

    fn start_next(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.pending.is_none() {
            return;
        }
        let Some(mut worker) = self.worker.take() else {
            return;
        };
        let request = self
            .pending
            .take()
            .expect("pending request checked before taking the worker");
        let generation = self.generation;
        let task = cx.background_spawn(async move {
            let result = worker.render(&request);
            (worker, request.source, result)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (worker, source, result) = task.await;
            let _ = this.update_in(cx, |studio, window, cx| {
                studio.worker = Some(worker);
                // Only commit output when no newer request is waiting for the worker.
                if studio.pending.is_none() && studio.generation == generation {
                    match result {
                        Ok(preview) => {
                            studio.replace_preview(preview, window);
                            studio.displayed_source = Some(source);
                        }
                        Err(error) => {
                            studio.source = studio.displayed_source.clone().unwrap_or_default();
                            studio.error = Some(
                                format!("Could not render {}. {error}", source.label()).into(),
                            );
                        }
                    }
                }
                studio.start_next(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn clear_preview(&mut self, window: &mut Window) {
        self.displayed_source = None;
        if let Some(previous) = self.preview.take() {
            retire(window, previous.image);
        }
    }

    pub(crate) fn replace_preview(&mut self, preview: Preview, window: &mut Window) {
        if let Some(probe) = &self.probe {
            probe.published.set(probe.published.get() + 1);
        }
        if let Some(previous) = self.preview.replace(preview) {
            retire(window, previous.image);
        }
    }
}

fn retire(window: &mut Window, image: Arc<RenderImage>) {
    if let Err(error) = window.drop_image(image) {
        eprintln!("Could not retire the previous preview image: {error:#}");
    }
}
