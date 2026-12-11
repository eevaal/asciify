use std::{fs::File, path::PathBuf, time::Instant};

use asciify_core::{
    Frame, GlyphMetrics, GlyphRamp, Ink, RenderSettings, SettingsError, Tone, decode_reader,
};

use crate::preview::{Preview, PreviewError, PreviewRenderer, orbital_sample};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Source {
    #[default]
    Sample,
    File {
        path: PathBuf,
        version: u64,
    },
    // Used by the desktop smoke test to drive distinct synthetic frames.
    #[cfg(test)]
    TestSample(u32),
}

impl Source {
    pub(crate) fn label(&self) -> String {
        match self {
            Self::Sample => "Orbital sample".into(),
            Self::File { path, .. } => path.file_name().map_or_else(
                || "Local image".into(),
                |name| name.to_string_lossy().into_owned(),
            ),
            #[cfg(test)]
            Self::TestSample(_) => "Test sample".into(),
        }
    }

    fn load(&self) -> Result<Frame, PreviewError> {
        match self {
            Self::Sample => Ok(orbital_sample(0)?),
            Self::File { path, .. } => Ok(decode_reader(File::open(path)?)?),
            #[cfg(test)]
            Self::TestSample(phase) => Ok(orbital_sample(*phase)?),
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
    fn settings(self) -> Result<RenderSettings<'static>, SettingsError> {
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
    source: Option<(Source, Frame)>,
    renderer: Option<PreviewRenderer>,
}

impl Worker {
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
            self.renderer = Some(PreviewRenderer::new()?);
        }
        let renderer = self
            .renderer
            .as_mut()
            .ok_or("preview renderer was not initialized")?;
        let mut preview = renderer.render(frame, request.controls.settings()?)?;
        preview.processing = started.elapsed();
        Ok(preview)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_replace_the_result_and_keep_the_same_decoded_source() {
        let source = Source::TestSample(1);
        let mut worker = Worker::default();
        let request = Request {
            source: source.clone(),
            controls: Controls::default(),
        };
        let first = worker.render(&request).unwrap();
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
        assert_eq!(first.grid.columns(), 160);
        assert_eq!(second.grid.columns(), 80);
        assert_ne!(first.image.id, second.image.id);
    }
}
