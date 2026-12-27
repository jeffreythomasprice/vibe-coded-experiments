use std::path::Path;

use audio_recorder_core::{
    mixdown::{self, MixdownError},
    resample::resample,
};
use audio_recorder_schema::manifest::Segment;

pub const RATE: u32 = 16_000;
const GAP_SAMPLES: usize = 8_000;
const SILENT_RMS: f32 = 1e-4;

#[derive(Debug, Clone)]
pub struct SegmentSpan {
    pub file: String,
    pub start_sample: usize,
    pub len: usize,
    pub offset_ns: u64,
}

#[derive(Debug, Clone, Default)]
pub struct DeviceAudio {
    pub samples: Vec<f32>,
    pub spans: Vec<SegmentSpan>,
}

impl DeviceAudio {
    pub fn load(session_dir: &Path, segments: &[&Segment]) -> Result<Self, MixdownError> {
        let mut audio = Self::default();
        let mut ordered: Vec<&&Segment> = segments.iter().collect();
        ordered.sort_by_key(|s| s.start_offset_ns);
        for seg in ordered {
            let path = session_dir.join(&seg.file);
            if !path.is_file() {
                tracing::warn!("skipping missing segment {}", path.display());
                continue;
            }
            let (mono, rate) = mixdown::read_segment_mono(&path)?;
            let resampled = resample(&mono, rate, RATE);
            if !audio.samples.is_empty() {
                audio.samples.resize(audio.samples.len() + GAP_SAMPLES, 0.0);
            }
            audio.spans.push(SegmentSpan {
                file: seg.file.clone(),
                start_sample: audio.samples.len(),
                len: resampled.len(),
                offset_ns: seg.start_offset_ns,
            });
            audio.samples.extend(resampled);
        }
        Ok(audio)
    }

    pub fn is_silent(&self) -> bool {
        if self.samples.is_empty() {
            return true;
        }
        let power = self.samples.iter().map(|s| (*s as f64) * (*s as f64)).sum::<f64>() / self.samples.len() as f64;
        (power.sqrt() as f32) < SILENT_RMS
    }

    pub fn locate(&self, sample: usize) -> Option<(u64, &str)> {
        let idx = self.spans.partition_point(|s| s.start_sample <= sample).checked_sub(1)?;
        let span = &self.spans[idx];
        let within = sample.saturating_sub(span.start_sample).min(span.len);
        Some((span.offset_ns + (within as u64 * 1_000_000_000) / RATE as u64, span.file.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locate_maps_samples_back_to_segment_time() {
        let audio = DeviceAudio {
            samples: vec![0.0; 100],
            spans: vec![
                SegmentSpan { file: "a".into(), start_sample: 0, len: 16_000, offset_ns: 5_000_000_000 },
                SegmentSpan { file: "b".into(), start_sample: 24_000, len: 16_000, offset_ns: 60_000_000_000 },
            ],
        };
        assert_eq!(audio.locate(8_000), Some((5_500_000_000, "a")));
        assert_eq!(audio.locate(24_000 + 16_000), Some((61_000_000_000, "b")));
        assert_eq!(audio.locate(20_000), Some((6_000_000_000, "a")));
    }

    #[test]
    fn prefers_lossless_and_falls_back_to_the_compressed_copy() {
        use std::{num::NonZeroU64, sync::atomic::AtomicBool};

        use audio_recorder_core::{compress, config::CompressionSettings, session::manifest};
        use audio_recorder_schema::manifest::{Direction, ManifestDevice, SegmentStatus};

        let dir = std::env::temp_dir().join(format!("audio-recorder-prefer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tracks")).unwrap();
        let spec = hound::WavSpec { channels: 1, sample_rate: 48_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(dir.join("tracks/a.wav"), spec).unwrap();
        for i in 0..48_000 {
            w.write_sample(((i as f32 * 0.05).sin() * 8_000.0) as i16).unwrap();
        }
        w.finalize().unwrap();
        let mut m = manifest::new_manifest("2026-01-01T00:00:00Z".into());
        m.ended_at = Some("2026-01-01T00:00:01Z".into());
        m.devices.insert("input:a".into(), ManifestDevice { description: "a".into(), direction: Direction::Input });
        m.segments.push(Segment {
            channels: NonZeroU64::new(1).unwrap(),
            compressed_file: None,
            device: "input:a".into(),
            end_offset_ns: Some(1_000_000_000),
            file: "tracks/a.wav".into(),
            frames: 48_000,
            sample_rate: NonZeroU64::new(48_000).unwrap(),
            start_offset_ns: 0,
            status: SegmentStatus::Complete,
        });
        manifest::save(&dir, &m).unwrap();
        compress::compress_session(&dir, &CompressionSettings::default(), &|_| {}, &AtomicBool::new(false)).unwrap();

        let loaded = || {
            let m = manifest::load(&dir).unwrap();
            DeviceAudio::load(&dir, &m.segments.iter().collect::<Vec<_>>()).unwrap()
        };
        let both = loaded();
        assert_eq!(both.spans[0].file, "tracks/a.flac");
        compress::delete_version(&dir, compress::AudioVersion::Lossless).unwrap();
        let compressed = loaded();
        assert_eq!(compressed.spans[0].file, "tracks/a.opus");
        assert_eq!(compressed.samples.len(), both.samples.len());
        assert!(!compressed.is_silent());
    }
}
