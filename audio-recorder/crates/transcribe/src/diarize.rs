use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use sherpa_rs::{
    diarize::{Diarize, DiarizeConfig},
    speaker_id::{EmbeddingExtractor, ExtractorConfig},
};

use crate::{assemble::Turn, audio::RATE, cluster::Voiceprint};

const SEGMENTATION_THRESHOLD: f32 = 0.5;
const MAX_PIECE_S: f64 = 8.0;
const MIN_PIECE_S: f64 = 0.4;
const SEGMENTATION_SHARE: f32 = 0.8;

#[derive(Debug, thiserror::Error)]
pub enum DiarizeFailure {
    #[error("failed to initialize diarization: {0}")]
    Init(String),
    #[error("cancelled")]
    Cancelled,
}

pub struct Diarizer {
    segmenter: Diarize,
    extractor: EmbeddingExtractor,
}

impl Diarizer {
    pub fn load(segmentation: &Path, embedding: &Path) -> Result<Self, DiarizeFailure> {
        let config = DiarizeConfig {
            num_clusters: Some(-1),
            threshold: Some(SEGMENTATION_THRESHOLD),
            min_duration_on: Some(0.2),
            min_duration_off: Some(0.5),
            provider: Some("cpu".to_string()),
            debug: false,
        };
        let segmenter = Diarize::new(segmentation, embedding, config).map_err(|e| DiarizeFailure::Init(e.to_string()))?;
        let extractor = EmbeddingExtractor::new(ExtractorConfig {
            model: embedding.to_string_lossy().into_owned(),
            provider: Some("cpu".to_string()),
            num_threads: Some(std::thread::available_parallelism().map_or(1, |n| n.get().min(4))),
            debug: false,
        })
        .map_err(|e| DiarizeFailure::Init(e.to_string()))?;
        Ok(Self { segmenter, extractor })
    }

    pub fn voiceprints(
        &mut self,
        samples: &[f32],
        progress: Arc<dyn Fn(f32) + Send + Sync>,
        cancel: Arc<AtomicBool>,
    ) -> Result<Vec<Voiceprint>, DiarizeFailure> {
        let pieces = pieces(&self.turns(samples, progress.clone(), cancel.clone())?);
        let mut prints = Vec::with_capacity(pieces.len());
        for (index, &(start_s, end_s)) in pieces.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(DiarizeFailure::Cancelled);
            }
            progress(SEGMENTATION_SHARE + (1.0 - SEGMENTATION_SHARE) * index as f32 / pieces.len() as f32);
            let at = |s: f64| ((s * RATE as f64) as usize).min(samples.len());
            match self.extractor.compute_speaker_embedding(samples[at(start_s)..at(end_s)].to_vec(), RATE) {
                Ok(embedding) if embedding.iter().all(|v| v.is_finite()) && embedding.iter().any(|v| *v != 0.0) => {
                    prints.push(Voiceprint { start_s, end_s, embedding });
                }
                Ok(_) => tracing::debug!("unusable voiceprint at {start_s:.1}s"),
                Err(e) => tracing::debug!("no voiceprint at {start_s:.1}s: {e}"),
            }
        }
        Ok(prints)
    }

    fn turns(
        &mut self,
        samples: &[f32],
        progress: Arc<dyn Fn(f32) + Send + Sync>,
        cancel: Arc<AtomicBool>,
    ) -> Result<Vec<Turn>, DiarizeFailure> {
        let flag = cancel.clone();
        let callback = Box::new(move |done: i32, total: i32| {
            if total > 0 {
                progress(SEGMENTATION_SHARE * done as f32 / total as f32);
            }
            i32::from(flag.load(Ordering::Relaxed))
        });
        let result = self.segmenter.compute(samples.to_vec(), Some(callback));
        if cancel.load(Ordering::Relaxed) {
            return Err(DiarizeFailure::Cancelled);
        }
        match result {
            Ok(segments) => Ok(segments
                .into_iter()
                .map(|s| Turn { start_s: s.start as f64, end_s: s.end as f64, speaker: s.speaker })
                .collect()),
            Err(e) => {
                tracing::warn!("diarization produced no speaker turns: {e}");
                Ok(Vec::new())
            }
        }
    }
}

/// Cuts turns into stretches holding a single voice, short enough that a missed
/// speaker change only spoils a little of them.
fn pieces(turns: &[Turn]) -> Vec<(f64, f64)> {
    let mut sorted: Vec<&Turn> = turns.iter().collect();
    sorted.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    let longest = sorted.iter().map(|t| t.end_s - t.start_s).fold(0.0, f64::max);

    let mut out = Vec::new();
    for turn in &sorted {
        let mut clean = vec![(turn.start_s, turn.end_s)];
        let first = sorted.partition_point(|t| t.start_s < turn.start_s - longest);
        for other in sorted[first..].iter().take_while(|t| t.start_s < turn.end_s) {
            if other.speaker == turn.speaker {
                continue;
            }
            clean = clean
                .into_iter()
                .flat_map(|(a, b)| {
                    if other.end_s <= a || other.start_s >= b {
                        [(a, b), (b, b)]
                    } else {
                        [(a, other.start_s), (other.end_s, b)]
                    }
                })
                .filter(|(a, b)| b > a)
                .collect();
        }
        for (a, b) in clean {
            let count = ((b - a) / MAX_PIECE_S).ceil().max(1.0) as usize;
            let len = (b - a) / count as f64;
            if len >= MIN_PIECE_S {
                out.extend((0..count).map(|k| (a + k as f64 * len, a + (k + 1) as f64 * len)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_drop_overlaps_and_split_long_turns() {
        let turn = |start_s, end_s, speaker| Turn { start_s, end_s, speaker };
        let turns = [turn(0.0, 10.0, 0), turn(4.0, 6.0, 1), turn(20.0, 40.0, 1), turn(50.0, 50.2, 0)];
        assert_eq!(
            pieces(&turns),
            [(0.0, 4.0), (6.0, 10.0), (20.0, 20.0 + 20.0 / 3.0), (20.0 + 20.0 / 3.0, 20.0 + 40.0 / 3.0), (20.0 + 40.0 / 3.0, 40.0)]
        );
    }
}
