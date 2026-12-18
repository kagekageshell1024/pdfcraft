//! PdfCraft JA patch: a stencil mask drawn far below its resolution is averaged down by a whole
//! factor before its ink is built.
//!
//! A copier's "compact" scan lays several one-bit masks of tens of megapixels over each page. Each
//! was given an RGB buffer of its own size and shrunk from there, which took seconds a page. The
//! mask alone, averaged in whole cells, is a few passes over one byte a sample; what is left to
//! shrink is less than twice the size it is drawn at.

use hayro_interpret::LumaData;
use kurbo::Affine;

/// `mask`, which `transform` draws about `target` device pixels large, averaged in cells of
/// `k × k` samples for the largest whole `k` that leaves it no smaller than `target`, and
/// `transform` scaled to draw the cells where their samples were. A mask drawn at more than half
/// its resolution, or one that can't be averaged, is returned as it is.
pub(crate) fn shrink(mask: LumaData, target: (u32, u32), transform: &mut Affine) -> LumaData {
    let k = (mask.width / target.0.max(1)).min(mask.height / target.1.max(1));
    if k < 2 {
        return mask;
    }
    match averaged(&mask.data, mask.width, mask.height, k) {
        Some((data, width, height)) => {
            *transform *= Affine::scale(f64::from(k));
            LumaData { data, width, height, ..mask }
        }
        None => mask,
    }
}

/// The coverage `data` (`width × height`) averaged in cells of `k × k` samples, with its new
/// width and height. A cell that reaches past the right or bottom edge counts what is missing as
/// uncovered, so every cell stands for the same area.
fn averaged(data: &[u8], width: u32, height: u32, k: u32) -> Option<(Vec<u8>, u32, u32)> {
    let (w, h, step) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?, usize::try_from(k).ok()?);
    if w == 0 || h == 0 || step == 0 || data.len() != w.checked_mul(h)? {
        return None;
    }
    let (new_width, new_height) = (width.div_ceil(k), height.div_ceil(k));
    let cells = usize::try_from(new_width).ok()?;
    let cell = u64::from(k) * u64::from(k);
    let mut out = Vec::new();
    out.try_reserve_exact(cells.checked_mul(usize::try_from(new_height).ok()?)?).ok()?;
    let mut sums = vec![0_u64; cells];
    for rows in data.chunks(w.checked_mul(step)?) {
        sums.fill(0);
        for row in rows.chunks_exact(w) {
            for (sum, samples) in sums.iter_mut().zip(row.chunks(step)) {
                *sum += samples.iter().map(|&v| u64::from(v)).sum::<u64>();
            }
        }
        out.extend(sums.iter().map(|&sum| u8::try_from((sum + cell / 2) / cell).unwrap_or(u8::MAX)));
    }
    Some((out, new_width, new_height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(data: Vec<u8>, width: u32, height: u32) -> LumaData {
        LumaData { data, width, height, interpolate: false, scale_factors: (1.0, 1.0) }
    }

    /// A mask drawn at a third of its size is averaged in whole cells that keep its coverage, and
    /// the transform draws each cell over the samples it stands for.
    #[test]
    fn a_mask_drawn_far_below_its_size_is_averaged_in_whole_cells() {
        // 7 × 6, covered on its left four columns: a 2.8-column stripe of ink.
        let data: Vec<u8> = (0..42).map(|i| if i % 7 < 4 { 255 } else { 0 }).collect();
        let covered: u64 = data.iter().map(|&v| u64::from(v)).sum();
        let mut transform = Affine::scale(1.0 / 3.0);
        let small = shrink(mask(data, 7, 6), (2, 2), &mut transform);
        assert_eq!((small.width, small.height, small.data.len()), (3, 2, 6));
        // Each cell stands for nine samples: the ink is all still there, within rounding.
        let kept: u64 = small.data.iter().map(|&v| u64::from(v) * 9).sum();
        assert!(kept.abs_diff(covered) <= 9 * 6, "{kept} of {covered}");
        // Full, partly covered, and the cell past the right edge (one column of the mask, bare).
        assert!(small.data[0] == 255 && small.data[1] > 0 && small.data[1] < 255 && small.data[2] == 0, "{:?}", small.data);
        // A cell is drawn as large as the three samples across it were.
        assert!((transform.as_coeffs()[0] - 1.0).abs() < 1e-9, "{transform:?}");
    }

    /// Drawn at more than half its size there is no whole cell to average: the mask and its
    /// transform are left alone.
    #[test]
    fn a_mask_drawn_near_its_size_is_left_alone() {
        let data: Vec<u8> = (0..42_u8).map(|i| i * 6).collect();
        let mut transform = Affine::scale(0.6);
        let same = shrink(mask(data.clone(), 7, 6), (5, 4), &mut transform);
        assert_eq!((same.width, same.height, same.data), (7, 6, data));
        assert_eq!(transform, Affine::scale(0.6));
    }
}
