use std::sync::OnceLock;

pub const EMBED_DIM: usize = 512;
const ROW_BYTES: usize = EMBED_DIM * size_of::<f32>();

#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row512(pub [f32; EMBED_DIM]);

impl Row512 {
    pub fn from_slice(values: &[f32]) -> Option<Self> {
        values.try_into().ok().map(Self)
    }

    pub fn as_slice(&self) -> &[f32] {
        &self.0
    }

    pub fn to_le_bytes(&self) -> [u8; ROW_BYTES] {
        let mut bytes = [0; ROW_BYTES];
        for (value, dest) in self.0.iter().zip(bytes.chunks_exact_mut(4)) {
            dest.copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    pub fn from_le_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != ROW_BYTES {
            return None;
        }
        let mut row = Self([0.0; EMBED_DIM]);
        for (value, chunk) in row.0.iter_mut().zip(bytes.chunks_exact(4)) {
            *value = f32::from_le_bytes(chunk.try_into().unwrap());
        }
        Some(row)
    }

    pub fn l2_normalize_in_place(&mut self) -> bool {
        let norm = self.0.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>().sqrt();
        if !norm.is_finite() || norm == 0.0 {
            return false;
        }
        for value in &mut self.0 {
            *value = (f64::from(*value) / norm) as f32;
        }
        true
    }
}

struct Kernels {
    dot: unsafe fn(&Row512, &Row512) -> f32,
    four: unsafe fn(&Row512, &[Row512; 4]) -> [f32; 4],
}

fn kernels() -> &'static Kernels {
    static KERNELS: OnceLock<Kernels> = OnceLock::new();
    KERNELS.get_or_init(|| {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            return Kernels { dot: x86::dot, four: x86::four };
        }
        Kernels { dot: scalar_dot, four: scalar_four }
    })
}

pub fn dot512(a: &Row512, b: &Row512) -> f32 {
    // SAFETY: dispatch selects an ISA supported by this CPU.
    unsafe { (kernels().dot)(a, b) }
}

/// Writes one score per row into the corresponding prefix of `out`.
pub fn gemv_1x4(q: &Row512, rows: &[Row512], out: &mut [f32]) {
    let out = &mut out[..rows.len()];
    let (groups, tail) = rows.as_chunks::<4>();
    let (scores, tail_scores) = out.as_chunks_mut::<4>();
    let kernel = kernels();
    for (group, scores) in groups.iter().zip(scores) {
        // SAFETY: dispatch selects an ISA supported by this CPU.
        *scores = unsafe { (kernel.four)(q, group) };
    }
    for (row, score) in tail.iter().zip(tail_scores) {
        *score = dot512(q, row);
    }
}

fn scalar_dot(a: &Row512, b: &Row512) -> f32 {
    let [mut s0, mut s1, mut s2, mut s3] = [0.0; 4];
    for i in (0..EMBED_DIM).step_by(4) {
        s0 += a.0[i] * b.0[i];
        s1 += a.0[i + 1] * b.0[i + 1];
        s2 += a.0[i + 2] * b.0[i + 2];
        s3 += a.0[i + 3] * b.0[i + 3];
    }
    (s0 + s1) + (s2 + s3)
}

fn scalar_four(q: &Row512, rows: &[Row512; 4]) -> [f32; 4] {
    let [a, b, c, d] = rows;
    let mut scores = [0.0; 4];
    for (i, &value) in q.0.iter().enumerate() {
        scores[0] += value * a.0[i];
        scores[1] += value * b.0[i];
        scores[2] += value * c.0[i];
        scores[3] += value * d.0[i];
    }
    scores
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use super::{EMBED_DIM, Row512};
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn dot(a: &Row512, b: &Row512) -> f32 {
        // SAFETY: Row512 is 64-byte aligned and each load covers eight in-bounds floats.
        unsafe {
            let mut sums = [_mm256_setzero_ps(); 4];
            for offset in (0..EMBED_DIM).step_by(32) {
                for (lane, sum) in sums.iter_mut().enumerate() {
                    let index = offset + lane * 8;
                    let a = _mm256_load_ps(a.0.as_ptr().add(index));
                    let b = _mm256_load_ps(b.0.as_ptr().add(index));
                    *sum = _mm256_fmadd_ps(a, b, *sum);
                }
            }
            horizontal_sum(_mm256_add_ps(
                _mm256_add_ps(sums[0], sums[1]),
                _mm256_add_ps(sums[2], sums[3]),
            ))
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn four(q: &Row512, rows: &[Row512; 4]) -> [f32; 4] {
        // SAFETY: all five rows are aligned and each offset loads eight in-bounds floats.
        unsafe {
            let mut sums = [_mm256_setzero_ps(); 4];
            for offset in (0..EMBED_DIM).step_by(8) {
                let query = _mm256_load_ps(q.0.as_ptr().add(offset));
                for (row, sum) in rows.iter().zip(&mut sums) {
                    let value = _mm256_load_ps(row.0.as_ptr().add(offset));
                    *sum = _mm256_fmadd_ps(query, value, *sum);
                }
            }
            sums.map(|sum| horizontal_sum(sum))
        }
    }

    #[target_feature(enable = "avx2")]
    fn horizontal_sum(value: __m256) -> f32 {
        let halves = _mm_add_ps(_mm256_castps256_ps128(value), _mm256_extractf128_ps::<1>(value));
        let pairs = _mm_hadd_ps(halves, halves);
        _mm_cvtss_f32(_mm_hadd_ps(pairs, pairs))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sq8Row512 {
    pub scale: f32,
    pub data: [i8; EMBED_DIM],
}

pub fn quantize_row512(row: &Row512) -> Sq8Row512 {
    let peak = row.0.iter().filter(|x| x.is_finite()).fold(0.0_f32, |peak, x| peak.max(x.abs()));
    let scale = peak / 127.0;
    let data = if scale == 0.0 {
        [0; EMBED_DIM]
    } else {
        row.0.map(|x| {
            if x.is_finite() { (x / scale).round().clamp(-127.0, 127.0) as i8 } else { 0 }
        })
    };
    Sq8Row512 { scale, data }
}

pub fn dot_sq8_i32(a: &Sq8Row512, b: &Sq8Row512) -> i32 {
    a.data.iter().zip(&b.data).map(|(&a, &b)| i32::from(a) * i32::from(b)).sum()
}

/// Projects centered rows onto two deterministic principal axes.
pub fn project_pca_2d(rows: &[Row512]) -> Vec<[f32; 2]> {
    if rows.len() <= 1 {
        return vec![[0.0; 2]; rows.len()];
    }
    let as_finite = |x: f32| if x.is_finite() { f64::from(x) } else { 0.0 };
    let mut mean = [0.0; EMBED_DIM];
    for row in rows {
        for (mean, &value) in mean.iter_mut().zip(&row.0) {
            *mean += as_finite(value);
        }
    }
    for mean in &mut mean {
        *mean /= rows.len() as f64;
    }
    let centered: Vec<[f64; EMBED_DIM]> = rows.iter().map(|row| {
        std::array::from_fn(|i| as_finite(row.0[i]) - mean[i])
    }).collect();
    let first = principal_axis(&centered, 31, None);
    let second = if rows.len() == 2 {
        [0.0; EMBED_DIM]
    } else {
        principal_axis(&centered, 53, Some(&first))
    };
    let mut projected = vec![[0.0; 2]; rows.len()];
    for (dimension, axis) in [first, second].iter().enumerate() {
        let values: Vec<_> = centered.iter().map(|row| inner(row, axis)).collect();
        let max = values.iter().fold(0.0_f64, |max, value| max.max(value.abs()));
        if max > 0.0 {
            for (point, value) in projected.iter_mut().zip(values) {
                point[dimension] = (value / max) as f32;
            }
        }
    }
    projected
}

fn inner(a: &[f64; EMBED_DIM], b: &[f64; EMBED_DIM]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn principal_axis(
    rows: &[[f64; EMBED_DIM]],
    seed: usize,
    previous: Option<&[f64; EMBED_DIM]>,
) -> [f64; EMBED_DIM] {
    let orthogonalize = |axis: &mut [f64; EMBED_DIM]| {
        if let Some(previous) = previous {
            let overlap = inner(axis, previous);
            for (value, &prior) in axis.iter_mut().zip(previous) {
                *value -= overlap * prior;
            }
        }
    };
    let mut axis = std::array::from_fn(|i| (((i + 1) * seed) % 127) as f64 - 63.0);
    orthogonalize(&mut axis);
    for round in 0..24 {
        let mut next = [0.0; EMBED_DIM];
        for row in rows {
            let coefficient = inner(row, &axis);
            for (value, &component) in next.iter_mut().zip(row) {
                *value += coefficient * component;
            }
        }
        let before = inner(&next, &next);
        orthogonalize(&mut next);
        let norm = inner(&next, &next).sqrt();
        if norm == 0.0 || norm <= before.sqrt() * 1e-12 {
            // A deterministic residual row also handles a seed orthogonal to the data.
            if round == 0 {
                let mut best_norm = 0.0;
                for row in rows {
                    let mut residual = *row;
                    orthogonalize(&mut residual);
                    let size = inner(&residual, &residual);
                    if size > best_norm && size > inner(row, row) * 1e-24 {
                        best_norm = size;
                        axis = residual;
                    }
                }
                if best_norm > 0.0 {
                    let norm = best_norm.sqrt();
                    for value in &mut axis {
                        *value /= norm;
                    }
                    continue;
                }
            }
            return [0.0; EMBED_DIM];
        }
        axis = next.map(|value| value / norm);
    }
    axis
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(seed: usize) -> Row512 {
        let mut row = Row512(std::array::from_fn(|i| (((i + 7) * seed) % 127) as f32 - 63.0));
        assert!(row.l2_normalize_in_place());
        row
    }

    #[test]
    fn scalar_and_dispatched_kernels_agree() {
        let q = row(43);
        let rows = [row(1), row(2), row(3), row(43), row(127 + 9), row(13), row(99)];
        let mut scores = [0.0; 7];
        gemv_1x4(&q, &rows, &mut scores);
        let scalar = scalar_four(&q, rows[..4].try_into().unwrap());
        for (index, (row, score)) in rows.iter().zip(scores).enumerate() {
            let expected = scalar_dot(&q, row);
            assert!((expected - dot512(&q, row)).abs() < 1e-5);
            assert!((expected - score).abs() < 1e-5);
            if index < 4 {
                assert!((expected - scalar[index]).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn row_layout_round_trip_and_norm_validation() {
        let value = row(11);
        assert_eq!(align_of::<Row512>(), 64);
        assert_eq!(size_of::<Row512>(), 2048);
        assert_eq!(value.0.as_ptr() as usize % 64, 0);
        assert_eq!(Row512::from_slice(value.as_slice()), Some(value));
        assert_eq!(Row512::from_le_bytes(&value.to_le_bytes()), Some(value));
        assert!(Row512::from_le_bytes(&[0; 4]).is_none());
        for invalid in [0.0, f32::INFINITY, f32::NAN] {
            assert!(!Row512([invalid; EMBED_DIM]).l2_normalize_in_place());
        }
        assert!(Row512([f32::MAX; EMBED_DIM]).l2_normalize_in_place());
    }

    #[test]
    fn quantization_accuracy_and_accumulator_width() {
        let (a, b) = (row(7), row(13));
        let (qa, qb) = (quantize_row512(&a), quantize_row512(&b));
        let approximate = dot_sq8_i32(&qa, &qb) as f32 * qa.scale * qb.scale;
        assert!((approximate - dot512(&a, &b)).abs() < 0.01);
        let max = quantize_row512(&Row512([1.0; EMBED_DIM]));
        assert_eq!(dot_sq8_i32(&max, &max), 512 * 127 * 127);
    }

    #[test]
    fn pca_is_finite_and_handles_degenerate_inputs() {
        let a = row(7);
        let b = row(13);
        assert!(project_pca_2d(&[]).is_empty());
        assert_eq!(project_pca_2d(&[a]), [[0.0, 0.0]]);
        assert_eq!(project_pca_2d(&[a; 3]), [[0.0, 0.0]; 3]);
        let two = project_pca_2d(&[a, b]);
        assert_eq!(two[0], [-two[1][0], 0.0]);
        assert_eq!(two[0][0].abs(), 1.0);
        let four = project_pca_2d(&[a, b, row(23), Row512([f32::NAN; EMBED_DIM])]);
        assert!(four.iter().flatten().all(|value| (-1.0..=1.0).contains(value)));
        assert!(four.iter().any(|p| p[1].abs() == 1.0));
    }
}
