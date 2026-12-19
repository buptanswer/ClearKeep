use crate::models::Sensitivity;
use crate::scanner::photo::{compute_block_ssim, compute_color_mad, PhotoFingerprint};
use crate::scanner::video::VideoFingerprint;

#[derive(Debug, Clone, Copy)]
pub struct PhotoMatchOutcome {
    pub similarity: f32,
    pub near_similar_only: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct VideoMatchOutcome {
    pub similarity: f32,
    pub near_similar_only: bool,
}

pub fn match_photos(
    a: &PhotoFingerprint,
    b: &PhotoFingerprint,
    sensitivity: Sensitivity,
) -> Option<PhotoMatchOutcome> {
    let ar_a = a.width as f64 / a.height.max(1) as f64;
    let ar_b = b.width as f64 / b.height.max(1) as f64;
    let ar_diff = (ar_a / ar_b).ln().abs();

    let max_ar_diff = match sensitivity {
        Sensitivity::Strict => 0.08,
        Sensitivity::Balanced => 0.16,
        Sensitivity::Relaxed => 0.24,
    };
    if ar_diff > max_ar_diff {
        return None;
    }

    let phash_dist = (a.phash ^ b.phash).count_ones();
    let dhash_dist = (a.dhash ^ b.dhash).count_ones();

    // Fast reject before computing SSIM/Color MAD
    let coarse_phash_cap = match sensitivity {
        Sensitivity::Strict => 5,
        Sensitivity::Balanced => 10,
        Sensitivity::Relaxed => 14,
    };
    if phash_dist > coarse_phash_cap {
        return None;
    }

    let block_ssim = compute_block_ssim(&a.gray32, &b.gray32);
    let color_mad = compute_color_mad(&a.color16, &b.color16);

    let is_strict = phash_dist <= 4 && dhash_dist <= 6 && block_ssim >= 0.92 && color_mad <= 11.0;
    let is_balanced = (phash_dist <= 8 && dhash_dist <= 11 && block_ssim >= 0.87 && color_mad <= 18.0)
        // High-compression WeChat thumbnail rescue branch
        || (phash_dist <= 3 && block_ssim >= 0.82 && color_mad <= 22.0);
    let is_relaxed = phash_dist <= 13 && dhash_dist <= 16 && block_ssim >= 0.78 && color_mad <= 28.0;

    let matched = match sensitivity {
        Sensitivity::Strict => is_strict,
        Sensitivity::Balanced => is_balanced,
        Sensitivity::Relaxed => is_relaxed,
    };
    if !matched {
        return None;
    }

    let phash_sim = 1.0 - (phash_dist as f64 / 64.0);
    let color_sim = (1.0 - color_mad / 64.0).clamp(0.0, 1.0);
    let sim = (0.45 * block_ssim + 0.35 * phash_sim + 0.20 * color_sim).clamp(0.0, 1.0) as f32;

    let near_similar_only = !is_balanced;
    Some(PhotoMatchOutcome {
        similarity: sim,
        near_similar_only,
    })
}

pub fn match_videos(
    a: &VideoFingerprint,
    b: &VideoFingerprint,
    sensitivity: Sensitivity,
) -> Option<VideoMatchOutcome> {
    if a.frame_phashes.is_empty() || b.frame_phashes.is_empty() {
        return None;
    }

    let min_dur = a.duration.min(b.duration);
    let dur_diff = (a.duration - b.duration).abs();
    let max_dur_diff = match sensitivity {
        Sensitivity::Strict => 0.8_f64.max(0.03 * min_dur),
        Sensitivity::Balanced => 1.5_f64.max(0.06 * min_dur),
        Sensitivity::Relaxed => 3.0_f64.max(0.12 * min_dur),
    };
    if min_dur > 0.0 && dur_diff > max_dur_diff {
        return None;
    }

    let ar_a = a.width as f64 / a.height.max(1) as f64;
    let ar_b = b.width as f64 / b.height.max(1) as f64;
    let ar_diff = (ar_a / ar_b).ln().abs();
    let max_ar = match sensitivity {
        Sensitivity::Strict => 0.09,
        Sensitivity::Balanced => 0.16,
        Sensitivity::Relaxed => 0.24,
    };
    if ar_diff > max_ar {
        return None;
    }

    let (max_frame_phash, max_median_phash, max_frame_color, min_ratio) = match sensitivity {
        Sensitivity::Strict => (6u32, 4u32, 16.0, 0.80),
        Sensitivity::Balanced => (11u32, 7u32, 24.0, 0.72),
        Sensitivity::Relaxed => (15u32, 10u32, 34.0, 0.60),
    };

    // Evaluate temporal shift delta in {-1, 0, +1} to tolerate short WeChat start/end trimming
    let mut best_score = -1.0f64;
    let mut best_outcome: Option<VideoMatchOutcome> = None;

    for delta in [-1isize, 0, 1] {
        let mut ph_dists = Vec::new();
        let mut col_mads = Vec::new();
        let mut agree = 0usize;
        let mut motion_agree = 0usize;

        for i in 0..a.frame_phashes.len() {
            let j = i as isize + delta;
            if j < 0 || j >= b.frame_phashes.len() as isize {
                continue;
            }
            let ju = j as usize;
            let pd = (a.frame_phashes[i] ^ b.frame_phashes[ju]).count_ones();
            let cm = compute_color_mad(&a.frame_colors[i], &b.frame_colors[ju]);
            ph_dists.push(pd);
            col_mads.push(cm);
            if pd <= max_frame_phash && cm <= max_frame_color {
                agree += 1;
            }
            if pd <= 16 && cm <= 16.0 {
                motion_agree += 1;
            }
        }
        if ph_dists.len() < 2 {
            continue;
        }
        let ratio = agree as f64 / ph_dists.len() as f64;
        let motion_ratio = motion_agree as f64 / ph_dists.len() as f64;
        ph_dists.sort_unstable();
        let median_ph = ph_dists[ph_dists.len() / 2];
        let avg_col = col_mads.iter().sum::<f64>() / col_mads.len() as f64;

        let primary_match = ratio >= min_ratio && median_ph <= max_median_phash;
        // Rescue branch for slightly trimmed / GOP-shifted fast-motion videos (only in Balanced/Relaxed):
        // strong spatial color agreement across frames compensates for transient high-frequency motion offset.
        let motion_rescue = matches!(sensitivity, Sensitivity::Balanced | Sensitivity::Relaxed)
            && motion_ratio >= 0.80
            && median_ph <= 12
            && avg_col <= 12.0;

        if primary_match || motion_rescue {
            let eff_ratio = if primary_match { ratio } else { motion_ratio };
            let sim = (0.50 * (1.0 - median_ph as f64 / 64.0)
                + 0.35 * (1.0 - (avg_col / 64.0).clamp(0.0, 1.0))
                + 0.15 * eff_ratio)
                .clamp(0.0, 1.0);
            if sim > best_score {
                best_score = sim;
                let near_only = !primary_match
                    && !(motion_ratio >= 0.80 && median_ph <= 12 && avg_col <= 12.0);
                best_outcome = Some(VideoMatchOutcome {
                    similarity: sim as f32,
                    near_similar_only: near_only,
                });
            }
        }
    }

    best_outcome
}

/// Union-Find structure for clustering duplicate items.
pub struct DisjointSet {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl DisjointSet {
    pub fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }

    pub fn find(&mut self, x: usize) -> usize {
        if self.parent[x] != x {
            let root = self.find(self.parent[x]);
            self.parent[x] = root;
        }
        self.parent[x]
    }

    pub fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        if self.rank[ra] < self.rank[rb] {
            self.parent[ra] = rb;
        } else if self.rank[ra] > self.rank[rb] {
            self.parent[rb] = ra;
        } else {
            self.parent[rb] = ra;
            self.rank[ra] += 1;
        }
    }
}

/// Anti-chaining split: ensures every item in a >2-member cluster directly matches
/// its anchor (preventing transitive A~B, B~C, A!~C snowballing).
pub fn split_by_anchor<T>(
    indices: &[usize],
    anchor_score: impl Fn(usize) -> f64,
    direct_match: impl Fn(usize, usize) -> Option<T>,
) -> Vec<Vec<(usize, Option<T>)>> {
    if indices.len() <= 2 {
        let mut sorted = indices.to_vec();
        sorted.sort_by(|&a, &b| {
            anchor_score(b)
                .partial_cmp(&anchor_score(a))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let anchor = sorted[0];
        let mut group = vec![(anchor, None)];
        for &m in &sorted[1..] {
            group.push((m, direct_match(anchor, m)));
        }
        return vec![group];
    }

    let mut remaining = indices.to_vec();
    remaining.sort_by(|&a, &b| {
        anchor_score(b)
            .partial_cmp(&anchor_score(a))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut clusters = Vec::new();
    while !remaining.is_empty() {
        let anchor = remaining.remove(0);
        let mut cluster = vec![(anchor, None)];
        let mut next_rem = Vec::new();
        for cand in remaining {
            if let Some(outcome) = direct_match(anchor, cand) {
                cluster.push((cand, Some(outcome)));
            } else {
                next_rem.push(cand);
            }
        }
        if cluster.len() >= 2 {
            clusters.push(cluster);
        }
        remaining = next_rem;
    }
    clusters
}
