//! Feature extraction, row-hash voting, coarse strip scanning, and exact pixel-by-pixel SAD
//! overlap verification inside the `15%..85%` sticky-bar-free band.

use std::collections::HashMap;

pub(super) const BYTES_PER_PIXEL: usize = 4;
const PROFILE_SAMPLES: usize = 64;
/// Mean per-channel RGB SAD at `delta_y == 0` below which a frame is treated as stationary.
const STATIC_MEAN_SAD: f64 = 1.25;
/// Fraction of pixels allowed to differ significantly (e.g. blinking caret) on a stationary frame.
const STATIC_MAX_DIFF_RATIO: f64 = 0.015;
/// Per-channel difference threshold for counting a pixel as visibly changed on a stationary frame.
const STATIC_PIXEL_DIFF: u16 = 16;
/// Maximum acceptable mean per-channel RGB SAD for a valid downward scroll match.
const MAX_MATCH_MEAN_SAD: f64 = 5.5;
/// Maximum number of occurrences of a row hash in the previous frame before treating it as common
/// background (blank/uniform lines) and excluding it from hash voting.
const MAX_HASH_MULTIPLICITY: usize = 8;

/// Precomputed per-row compact features inside the `15%..85%` safe band.
#[derive(Clone, Debug)]
pub(super) struct BandFeatures {
    hashes: Vec<u64>,
    profiles: Vec<[u8; PROFILE_SAMPLES]>,
    distinctiveness: Vec<u32>,
}

pub(super) fn extract_band_features(
    frame: &[u8],
    row_bytes: usize,
    safe_top: u32,
    safe_bottom: u32,
    match_width: u32,
) -> BandFeatures {
    let band_h = (safe_bottom - safe_top) as usize;
    let mw = match_width as usize;
    let mut hashes = Vec::with_capacity(band_h);
    let mut profiles = Vec::with_capacity(band_h);
    let mut distinctiveness = Vec::with_capacity(band_h);

    for r in 0..band_h {
        let row =
            &frame[(safe_top as usize + r) * row_bytes..(safe_top as usize + r + 1) * row_bytes];
        let mut profile = [0u8; PROFILE_SAMPLES];
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut horiz_energy: u32 = 0;

        let mut prev_luma = 0u8;
        for (i, slot) in profile.iter_mut().enumerate() {
            let x = (i * mw) / PROFILE_SAMPLES;
            let off = x * BYTES_PER_PIXEL;
            let c0 = row[off];
            let c1 = row[off + 1];
            let c2 = row[off + 2];
            // Symmetric across c0 & c2 so BGRA and RGBA produce identical luminance profiles.
            let luma = ((u16::from(c0) + u16::from(c1) * 2 + u16::from(c2)) >> 2) as u8;
            *slot = luma;
            if i > 0 {
                horiz_energy += u32::from(luma.abs_diff(prev_luma));
            }
            prev_luma = luma;
            for byte in [c0 >> 2, c1 >> 2, c2 >> 2] {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }

        let vert_energy = if r > 0 {
            let prev: &[u8; PROFILE_SAMPLES] = &profiles[r - 1];
            profile
                .iter()
                .zip(prev.iter())
                .map(|(&a, &b)| u32::from(a.abs_diff(b)))
                .sum::<u32>()
        } else {
            0
        };

        hashes.push(hash);
        profiles.push(profile);
        distinctiveness.push(horiz_energy + vert_energy);
    }

    BandFeatures {
        hashes,
        profiles,
        distinctiveness,
    }
}

pub(super) fn is_stationary_band(
    prev: &[u8],
    curr: &[u8],
    row_bytes: usize,
    safe_top: u32,
    safe_bottom: u32,
    match_width: u32,
) -> bool {
    let band_h = (safe_bottom - safe_top) as usize;
    let mw = match_width as usize;
    let step_x = (mw / 256).max(1);
    let mut total_sad: u64 = 0;
    let mut diff_pixels: usize = 0;
    let mut sampled_pixels: usize = 0;

    for r in 0..band_h {
        let base = (safe_top as usize + r) * row_bytes;
        let row_p = &prev[base..base + row_bytes];
        let row_c = &curr[base..base + row_bytes];
        let mut x = 0;
        while x < mw {
            let off = x * BYTES_PER_PIXEL;
            let d0 = u16::from(row_p[off].abs_diff(row_c[off]));
            let d1 = u16::from(row_p[off + 1].abs_diff(row_c[off + 1]));
            let d2 = u16::from(row_p[off + 2].abs_diff(row_c[off + 2]));
            total_sad += u64::from(d0 + d1 + d2);
            if d0.max(d1).max(d2) > STATIC_PIXEL_DIFF {
                diff_pixels += 1;
            }
            sampled_pixels += 1;
            x += step_x;
        }
    }

    if sampled_pixels == 0 {
        return true;
    }
    let mean_sad = total_sad as f64 / (sampled_pixels as f64 * 3.0);
    let diff_ratio = diff_pixels as f64 / sampled_pixels as f64;
    mean_sad <= STATIC_MEAN_SAD && diff_ratio <= STATIC_MAX_DIFF_RATIO
}

pub(super) fn find_downward_candidates(
    prev: &BandFeatures,
    curr: &BandFeatures,
    band_h: u32,
    min_overlap: u32,
    max_delta: u32,
) -> Vec<u32> {
    let band_len = band_h as usize;
    let max_d = max_delta as usize;
    let mut prev_index: HashMap<u64, Vec<usize>> = HashMap::with_capacity(band_len);
    for (yp, &h) in prev.hashes.iter().enumerate() {
        prev_index.entry(h).or_default().push(yp);
    }

    // Stage 1A: Rare row-hash voting.
    let mut votes = vec![0u32; max_d + 1];
    let limit_yc = band_len.saturating_sub(min_overlap as usize);
    for (yc, &h) in curr.hashes[..limit_yc].iter().enumerate() {
        if let Some(positions) = prev_index.get(&h) {
            if positions.len() > MAX_HASH_MULTIPLICITY {
                continue;
            }
            for &yp in positions {
                if yp > yc {
                    let d = yp - yc;
                    if d <= max_d {
                        let bonus = if yc + 1 < band_len
                            && yp + 1 < band_len
                            && curr.hashes[yc + 1] == prev.hashes[yp + 1]
                        {
                            3
                        } else {
                            1
                        };
                        votes[d] = votes[d].saturating_add(bonus);
                    }
                }
            }
        }
    }

    let mut ranked_votes: Vec<(u32, u32)> = votes
        .iter()
        .enumerate()
        .skip(1)
        .filter(|&(_, &v)| v > 0)
        .map(|(d, &v)| (v, d as u32))
        .collect();
    ranked_votes.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut candidates: Vec<u32> = ranked_votes.into_iter().take(8).map(|(_, d)| d).collect();

    // Stage 1B: Coarse profile strip scan fallback (handles subpixel / AA differences).
    let strip_h = ((band_len / 6).clamp(6, 28))
        .min(min_overlap as usize)
        .max(2);
    let search_top_limit = (band_len / 3).min(band_len.saturating_sub(strip_h + 1));
    let mut best_strip_y = 0usize;
    let mut best_energy = 0u64;
    for sy in 0..=search_top_limit {
        let energy: u64 = curr.distinctiveness[sy..sy + strip_h]
            .iter()
            .map(|&e| u64::from(e))
            .sum();
        if energy > best_energy {
            best_energy = energy;
            best_strip_y = sy;
        }
    }

    let max_coarse_d = max_d.min(band_len.saturating_sub(best_strip_y + strip_h));
    if max_coarse_d >= 1 {
        let mut coarse_scores: Vec<(u64, u32)> = Vec::with_capacity(max_coarse_d);
        for d in 1..=max_coarse_d {
            let mut sad = 0u64;
            for r in 0..strip_h {
                let cp = &curr.profiles[best_strip_y + r];
                let pp = &prev.profiles[best_strip_y + d + r];
                for i in 0..PROFILE_SAMPLES {
                    sad += u64::from(cp[i].abs_diff(pp[i]));
                }
            }
            coarse_scores.push((sad, d as u32));
        }
        coarse_scores.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, d) in coarse_scores.into_iter().take(6) {
            for near in [d.saturating_sub(1), d, d.saturating_add(1)] {
                if near >= 1 && near <= max_delta && !candidates.contains(&near) {
                    candidates.push(near);
                }
            }
        }
    }

    candidates
}

pub(super) fn verify_downward_candidates(
    prev: &[u8],
    curr: &[u8],
    row_bytes: usize,
    safe_top: u32,
    safe_bottom: u32,
    match_width: u32,
    candidates: &[u32],
) -> Option<u32> {
    let band_h = (safe_bottom - safe_top) as usize;
    let mw = match_width as usize;
    let mut best: Option<(u32, f64)> = None;

    for &delta in candidates {
        let d = delta as usize;
        if d == 0 || d >= band_h {
            continue;
        }
        let overlap_h = band_h - d;
        let Some((mean_sad, textured)) = exact_overlap_sad(
            prev,
            curr,
            row_bytes,
            safe_top as usize + d,
            safe_top as usize,
            overlap_h,
            mw,
            MAX_MATCH_MEAN_SAD,
        ) else {
            continue;
        };
        if !textured || mean_sad > MAX_MATCH_MEAN_SAD {
            continue;
        }
        let better = match best {
            None => true,
            Some((best_d, best_sad)) => {
                // When SAD scores are effectively tied, prefer the smaller displacement (larger overlap).
                if (mean_sad - best_sad).abs() <= 0.25 {
                    delta < best_d
                } else {
                    mean_sad < best_sad
                }
            }
        };
        if better {
            best = Some((delta, mean_sad));
        }
    }

    best.map(|(delta, _)| delta)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn has_upward_match(
    prev: &[u8],
    curr: &[u8],
    prev_features: &BandFeatures,
    curr_features: &BandFeatures,
    row_bytes: usize,
    safe_top: u32,
    safe_bottom: u32,
    match_width: u32,
    min_overlap: u32,
    max_delta: u32,
) -> bool {
    // Reuse downward candidate finder with roles swapped to detect upward scrolling.
    let candidates = find_downward_candidates(
        curr_features,
        prev_features,
        safe_bottom - safe_top,
        min_overlap,
        max_delta,
    );
    verify_downward_candidates(
        curr,
        prev,
        row_bytes,
        safe_top,
        safe_bottom,
        match_width,
        &candidates,
    )
    .is_some()
}

/// Computes exact per-pixel RGB SAD over `overlap_h` rows × `match_w` columns, returning
/// `None` early if the cumulative error already exceeds `max_mean_sad`.
#[allow(clippy::too_many_arguments)]
fn exact_overlap_sad(
    img_a: &[u8],
    img_b: &[u8],
    row_bytes: usize,
    start_row_a: usize,
    start_row_b: usize,
    overlap_h: usize,
    match_w: usize,
    max_mean_sad: f64,
) -> Option<(f64, bool)> {
    let total_channels = (overlap_h * match_w * 3) as f64;
    if total_channels == 0.0 {
        return None;
    }
    let max_total_sad = (max_mean_sad * total_channels).ceil() as u64;
    let first_off = start_row_b * row_bytes;
    let ref_rgb = [img_b[first_off], img_b[first_off + 1], img_b[first_off + 2]];

    let mut total_sad: u64 = 0;
    let mut textured = false;
    let compare_bytes = match_w * BYTES_PER_PIXEL;

    for r in 0..overlap_h {
        let a_base = (start_row_a + r) * row_bytes;
        let b_base = (start_row_b + r) * row_bytes;
        let row_a = &img_a[a_base..a_base + compare_bytes];
        let row_b = &img_b[b_base..b_base + compare_bytes];
        let (px_a, _) = row_a.as_chunks::<BYTES_PER_PIXEL>();
        let (px_b, _) = row_b.as_chunks::<BYTES_PER_PIXEL>();

        for (pa, pb) in px_a.iter().zip(px_b.iter()) {
            total_sad += u64::from(pa[0].abs_diff(pb[0]))
                + u64::from(pa[1].abs_diff(pb[1]))
                + u64::from(pa[2].abs_diff(pb[2]));
            if !textured
                && (pb[0].abs_diff(ref_rgb[0]) > 4
                    || pb[1].abs_diff(ref_rgb[1]) > 4
                    || pb[2].abs_diff(ref_rgb[2]) > 4)
            {
                textured = true;
            }
        }
        if total_sad > max_total_sad {
            return None;
        }
    }

    Some((total_sad as f64 / total_channels, textured))
}
