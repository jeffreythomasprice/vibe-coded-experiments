use kodama::{Method, linkage};

pub const DEFAULT_THRESHOLD: f32 = 0.6;
const ANCHOR_MIN_S: f64 = 2.0;
const SPEAKER_MIN_S: f64 = 30.0;
const SPEAKER_MIN_SHARE: f64 = 0.05;

#[derive(Debug, Clone, PartialEq)]
pub struct Voiceprint {
    pub start_s: f64,
    pub end_s: f64,
    pub embedding: Vec<f32>,
}

impl Voiceprint {
    fn duration(&self) -> f64 {
        self.end_s - self.start_s
    }
}

fn normalize(v: &mut [f32]) {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        v.iter_mut().for_each(|x| *x /= norm);
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

struct Forest {
    parent: Vec<usize>,
    seconds: Vec<f64>,
}

impl Forest {
    fn root(&self, mut node: usize) -> usize {
        while self.parent[node] != node {
            node = self.parent[node];
        }
        node
    }

    fn roots(&self, leaves: usize) -> Vec<usize> {
        (0..leaves).map(|i| self.root(i)).collect()
    }
}

/// Returns one speaker number per voiceprint, numbered from zero without gaps.
///
/// Only long voiceprints are clustered, since short ones are too noisy to define a
/// voice. Clusters with enough speech become speakers and everything else joins the
/// most similar one. With `num_speakers`, merging continues past the threshold to
/// the last point that still has that many substantial clusters, so that isolated
/// outliers do not take up a speaker.
pub fn cluster(prints: &[Voiceprint], threshold: f32, num_speakers: Option<usize>) -> Vec<usize> {
    if prints.is_empty() {
        return Vec::new();
    }
    let unit: Vec<Vec<f32>> = prints
        .iter()
        .map(|p| {
            let mut v = p.embedding.clone();
            normalize(&mut v);
            v
        })
        .collect();

    let mut anchors: Vec<usize> = (0..prints.len()).filter(|&i| prints[i].duration() >= ANCHOR_MIN_S).collect();
    if anchors.is_empty() {
        anchors = (0..prints.len()).collect();
    }
    let n = anchors.len();
    let mut distances = Vec::with_capacity(n * (n - 1) / 2);
    for (row, &i) in anchors.iter().enumerate() {
        distances.extend(anchors[row + 1..].iter().map(|&j| (1.0 - dot(&unit[i], &unit[j])).max(0.0)));
    }
    let dendrogram = linkage(&mut distances, n, Method::Average);
    let steps = dendrogram.steps();

    let total: f64 = anchors.iter().map(|&i| prints[i].duration()).sum();
    let min_seconds = SPEAKER_MIN_S.min(total * SPEAKER_MIN_SHARE);

    let mut forest = Forest {
        parent: (0..n + steps.len()).collect(),
        seconds: anchors.iter().map(|&i| prints[i].duration()).collect(),
    };
    let mut substantial = forest.seconds.iter().filter(|&&s| s >= min_seconds).count();
    let mut counts = vec![substantial];
    for (index, step) in steps.iter().enumerate() {
        let (a, b) = (forest.seconds[step.cluster1], forest.seconds[step.cluster2]);
        forest.parent[step.cluster1] = n + index;
        forest.parent[step.cluster2] = n + index;
        forest.seconds.push(a + b);
        substantial += usize::from(a + b >= min_seconds);
        substantial -= usize::from(a >= min_seconds) + usize::from(b >= min_seconds);
        counts.push(substantial);
    }

    let applied = match num_speakers {
        Some(k) => counts.iter().rposition(|&c| c >= k).unwrap_or_else(|| n.saturating_sub(k)),
        None => steps.iter().take_while(|s| s.dissimilarity <= threshold).count(),
    };
    for step in &steps[applied..] {
        forest.parent[step.cluster1] = step.cluster1;
        forest.parent[step.cluster2] = step.cluster2;
    }
    let roots = forest.roots(n);

    let mut clusters: Vec<usize> = roots.clone();
    clusters.sort_unstable();
    clusters.dedup();
    clusters.sort_by(|&a, &b| forest.seconds[b].total_cmp(&forest.seconds[a]));
    let mut speakers: Vec<usize> = clusters.iter().copied().filter(|&c| forest.seconds[c] >= min_seconds).collect();
    if speakers.is_empty() {
        speakers = clusters.into_iter().take(num_speakers.unwrap_or(1)).collect();
    } else if let Some(k) = num_speakers {
        speakers.truncate(k);
    }

    let mut centroids = vec![vec![0.0f32; unit[0].len()]; speakers.len()];
    let mut labels: Vec<Option<usize>> = vec![None; prints.len()];
    for (&i, root) in anchors.iter().zip(&roots) {
        if let Some(speaker) = speakers.iter().position(|s| s == root) {
            labels[i] = Some(speaker);
            let weight = prints[i].duration() as f32;
            centroids[speaker].iter_mut().zip(&unit[i]).for_each(|(c, x)| *c += x * weight);
        }
    }
    centroids.iter_mut().for_each(|c| normalize(c));

    labels
        .into_iter()
        .zip(&unit)
        .map(|(label, v)| {
            label.unwrap_or_else(|| {
                (0..centroids.len())
                    .max_by(|&a, &b| dot(&centroids[a], v).total_cmp(&dot(&centroids[b], v)))
                    .unwrap_or(0)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn print(seconds: f64, angle_deg: f32) -> Voiceprint {
        let a = angle_deg.to_radians();
        Voiceprint { start_s: 0.0, end_s: seconds, embedding: vec![a.cos(), a.sin()] }
    }

    fn many(seconds: f64, angle_deg: f32, count: usize) -> Vec<Voiceprint> {
        (0..count).map(|i| print(seconds, angle_deg + i as f32 * 0.5)).collect()
    }

    #[test]
    fn separates_voices_and_absorbs_short_and_rare_ones() {
        let mut prints = many(5.0, 0.0, 10);
        prints.extend(many(5.0, 90.0, 10));
        prints.push(print(1.0, 80.0));
        prints.push(print(3.0, 200.0));
        let labels = cluster(&prints, DEFAULT_THRESHOLD, None);
        assert!(labels[..10].iter().all(|&l| l == labels[0]));
        assert!(labels[10..20].iter().all(|&l| l == labels[10]));
        assert_ne!(labels[0], labels[10]);
        assert_eq!(labels[20], labels[10]);
        assert_eq!(labels[21], labels[10]);
    }

    #[test]
    fn num_speakers_merges_voices_but_is_not_spent_on_outliers() {
        let mut prints = many(5.0, 0.0, 10);
        prints.extend(many(5.0, 90.0, 10));
        prints.extend(many(5.0, 130.0, 10));
        prints.push(print(3.0, 250.0));
        let two = cluster(&prints, DEFAULT_THRESHOLD, Some(2));
        assert_ne!(two[0], two[10]);
        assert_eq!(two[10], two[20]);
        let three = cluster(&prints, DEFAULT_THRESHOLD, Some(3));
        assert!(three[0] != three[10] && three[10] != three[20] && three[0] != three[20]);
    }

    #[test]
    fn handles_tiny_inputs() {
        assert!(cluster(&[], DEFAULT_THRESHOLD, None).is_empty());
        assert_eq!(cluster(&[print(0.5, 0.0)], DEFAULT_THRESHOLD, None), [0]);
        assert_eq!(cluster(&[print(0.5, 0.0), print(0.5, 90.0)], DEFAULT_THRESHOLD, Some(5)).len(), 2);
    }

    #[test]
    fn short_recordings_keep_brief_speakers() {
        let mut prints = many(4.0, 0.0, 5);
        prints.extend(many(4.0, 90.0, 5));
        let labels = cluster(&prints, DEFAULT_THRESHOLD, None);
        assert_ne!(labels[0], labels[5]);
    }
}
