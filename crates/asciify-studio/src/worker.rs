use std::{fs::File, path::PathBuf, time::Instant};

use asciify_core::{
    Frame, GlyphMetrics, GlyphRamp, Ink, RenderSettings, SettingsError, Tone, decode_reader,
};

use crate::preview::{Preview, PreviewError, PreviewRenderer, orbital_sample};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Sample(u32),
    File { path: PathBuf, version: u64 },
}

impl Default for Source {
    fn default() -> Self {
        Self::Sample(0)
    }
}

impl Source {
    pub(crate) fn label(&self) -> String {
        match self {
            Self::Sample(_) => "Orbital sample".into(),
            Self::File { path, .. } => path.file_name().map_or_else(
                || "Local image".into(),
                |name| name.to_string_lossy().into_owned(),
            ),
        }
    }

    fn load(&self) -> Result<Frame, PreviewError> {
        match self {
            Self::Sample(phase) => Ok(orbital_sample(*phase)?),
            Self::File { path, .. } => Ok(decode_reader(File::open(path)?)?),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Controls {
    pub(crate) columns: u16,
    pub(crate) brightness: i16,
    pub(crate) contrast: i16,
    pub(crate) gamma: i16,
    pub(crate) ink: Ink,
    pub(crate) inverted: bool,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            columns: 160,
            brightness: 0,
            contrast: 100,
            gamma: 100,
            ink: Ink::LightOnDark,
            inverted: false,
        }
    }
}

impl Controls {
    pub(crate) fn settings(self) -> Result<RenderSettings<'static>, SettingsError> {
        let tone = Tone::new(
            f64::from(self.brightness) / 100.0,
            f64::from(self.contrast) / 100.0,
            f64::from(self.gamma) / 100.0,
            self.inverted,
        )?;
        RenderSettings::new(
            self.columns.into(),
            240,
            GlyphMetrics::REFERENCE,
            GlyphRamp::default(),
            tone,
            self.ink,
        )
    }
}

pub(crate) struct Request {
    pub(crate) source: Source,
    pub(crate) controls: Controls,
}

#[derive(Default)]
pub(crate) struct Worker {
    backend: asciify_renderer::Backend,
    source: Option<(Source, Frame)>,
    renderer: Option<PreviewRenderer>,
}

impl Worker {
    pub(crate) fn new(backend: asciify_renderer::Backend) -> Self {
        Self {
            backend,
            ..Self::default()
        }
    }

    pub(crate) fn render(&mut self, request: &Request) -> Result<Preview, PreviewError> {
        let started = Instant::now();
        if self
            .source
            .as_ref()
            .is_none_or(|(source, _)| source != &request.source)
        {
            let frame = request.source.load()?;
            self.source = Some((request.source.clone(), frame));
        }
        let (_, frame) = self.source.as_ref().ok_or("source was not loaded")?;
        if self.renderer.is_none() {
            self.renderer = Some(PreviewRenderer::new(self.backend)?);
        }
        let renderer = self
            .renderer
            .as_mut()
            .ok_or("preview renderer was not initialized")?;
        let mut preview = renderer.render(frame.view(), request.controls.settings()?)?;
        preview.processing = started.elapsed();
        Ok(preview)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_replace_the_result_and_keep_the_same_decoded_source() {
        let source = Source::Sample(1);
        let mut worker = Worker::default();
        let request = Request {
            source: source.clone(),
            controls: Controls::default(),
        };
        let first = worker.render(&request).unwrap();
        let cached_pixels = |worker: &Worker| {
            worker
                .source
                .as_ref()
                .unwrap()
                .1
                .view()
                .row(0)
                .unwrap()
                .as_ptr()
        };
        let first_source = cached_pixels(&worker);
        let settings = Controls {
            columns: 80,
            ..request.controls
        };
        let second = worker
            .render(&Request {
                source,
                controls: settings,
            })
            .unwrap();
        assert_eq!(first.input, second.input);
        assert_eq!(cached_pixels(&worker), first_source);
        assert_eq!(first.grid.columns(), 160);
        assert_eq!(second.grid.columns(), 80);
        assert_ne!(first.image.id, second.image.id);
    }
}
