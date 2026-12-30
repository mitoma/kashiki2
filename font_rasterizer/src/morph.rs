//! 2 つのグリフの輪郭を GPU 上で補間するモーフィングの設定。
//!
//! 各グリフは登録時に、全輪郭を 1 本の閉じた曲線列 (連鎖) にしておく (`windfoil::chain`)。
//! GPU 対応 (`MorphPairing`) ではシェーダーが index の規則で曲線を選び、CPU 対応では
//! 弧長に沿って 2 つの連鎖を同数の曲線へ分割してから upload する。
//! いずれもイージング済みの進行度で制御点を線形補間する。

use web_time::Duration;

use crate::{motion::MotionFlags, vector_vertex::QuadraticCurve as Curve, windfoil::chain};

/// 曲線数が少ない側の連鎖を、多い側の index へ対応付ける規則。
///
/// 足りない分は、対応元の曲線の重心に潰れた曲線
/// (始点 = 制御点 = 終点) で埋める。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MorphPairing {
    /// index j を floor(j * 少ない側の曲線数 / 多い側の曲線数) の曲線へ対応付ける。
    /// 潰れた曲線が連鎖全体に散らばるので、変形が一か所に偏りにくい。
    #[default]
    Proportional,
    /// 少ない側の曲線を先頭から順に使い、足りない分は最後の曲線の終点で埋める。
    TailPadding,
}

/// windfoil.wgsl の MORPH_TAIL_PADDING_BIT と一致させる (MotionFlags の予約ビット 22)。
const TAIL_PADDING_BIT: u32 = 1 << 22;

/// インスタンスのモーフィングの進行。既存のモーション (移動・回転など) とは独立に進む。
#[derive(Clone, Copy, Debug)]
pub struct MorphTiming {
    /// 進行度のイージング。MotionFlags の motion type (ease in/out・loop) と
    /// motion detail の TO_CURRENT / TURN_BACK、easing function だけを使い、motion target は無視する。
    pub easing: MotionFlags,
    pub pairing: MorphPairing,
    pub start_time: u32,
    pub duration: Duration,
}

impl MorphTiming {
    pub fn new(easing: MotionFlags, start_time: u32, duration: Duration) -> Self {
        Self {
            easing,
            pairing: MorphPairing::default(),
            start_time,
            duration,
        }
    }

    pub fn with_pairing(mut self, pairing: MorphPairing) -> Self {
        self.pairing = pairing;
        self
    }

    pub(crate) fn as_raw(timing: Option<&Self>) -> [u32; 3] {
        // モーフの指定がなければ進行度は常に 1 (変形後のグリフ) になる。
        let Some(timing) = timing else {
            return [0; 3];
        };
        let pairing = match timing.pairing {
            MorphPairing::Proportional => 0,
            MorphPairing::TailPadding => TAIL_PADDING_BIT,
        };
        [
            u32::from(timing.easing) | pairing,
            timing.start_time,
            timing.duration.as_millis() as u32,
        ]
    }
}

pub(crate) fn pair_chains_on_cpu(from: &[Curve], to: &[Curve]) -> (Vec<Curve>, Vec<Curve>) {
    let from = chain(from);
    let mut to = chain(to);
    if from.is_empty() {
        let point = to.first().map_or([0.0; 2], |curve| curve.start);
        return (vec![point_curve(point); to.len()], to);
    }
    if to.is_empty() {
        let point = from[0].start;
        let count = from.len();
        return (from, vec![point_curve(point); count]);
    }

    let from_metrics = ChainMetrics::new(&from);
    let to_metrics = ChainMetrics::new(&to);
    if from_metrics.total <= f32::EPSILON && to_metrics.total <= f32::EPSILON {
        let count = from.len().max(to.len());
        return (
            vec![point_curve(from[0].start); count],
            vec![point_curve(to[0].start); count],
        );
    }
    if from_metrics.total <= f32::EPSILON {
        return (vec![point_curve(from[0].start); to.len()], to);
    }
    if to_metrics.total <= f32::EPSILON {
        let count = from.len();
        return (from, vec![point_curve(to[0].start); count]);
    }

    let offset = best_chain_offset(&from, &to);
    to = rotate_chain(&to, offset);
    let to_metrics = ChainMetrics::new(&to);
    let boundaries = common_boundaries(&from_metrics, &to_metrics);
    (
        split_chain(&from, &from_metrics, &boundaries),
        split_chain(&to, &to_metrics, &boundaries),
    )
}

fn point_curve(point: [f32; 2]) -> Curve {
    Curve {
        start: point,
        control: point,
        end: point,
    }
}

struct ChainMetrics {
    lengths: Vec<f32>,
    cumulative: Vec<f32>,
    total: f32,
}

impl ChainMetrics {
    fn new(chain: &[Curve]) -> Self {
        let lengths = chain.iter().copied().map(curve_length).collect::<Vec<_>>();
        let mut total = 0.0;
        let cumulative = lengths
            .iter()
            .map(|length| {
                total += length;
                total
            })
            .collect();
        Self {
            lengths,
            cumulative,
            total,
        }
    }

    fn normalized_boundaries(&self) -> impl Iterator<Item = f32> + '_ {
        std::iter::once(0.0)
            .chain(self.cumulative.iter().map(|length| length / self.total))
            .chain(std::iter::once(1.0))
    }

    fn parameter_after(&self, distance: f32) -> (usize, f32) {
        let boundary_tolerance = self.total * 1e-6;
        for (index, &length) in self.lengths.iter().enumerate() {
            let end = self.cumulative[index];
            if distance < end - boundary_tolerance {
                let start = end - length;
                let local = if length > f32::EPSILON {
                    ((distance - start) / length).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                return (index, local);
            }
        }
        (self.lengths.len() - 1, 1.0)
    }
}

fn curve_length(curve: Curve) -> f32 {
    const STEPS: usize = 16;
    let mut length = 0.0;
    let mut previous = curve.start;
    for step in 1..=STEPS {
        let point = curve_at(curve, step as f32 / STEPS as f32);
        length += distance(previous, point);
        previous = point;
    }
    length
}

fn curve_at(curve: Curve, parameter: f32) -> [f32; 2] {
    let inverse = 1.0 - parameter;
    std::array::from_fn(|axis| {
        inverse * inverse * curve.start[axis]
            + 2.0 * inverse * parameter * curve.control[axis]
            + parameter * parameter * curve.end[axis]
    })
}

fn curve_subsection(curve: Curve, first: f32, last: f32) -> Curve {
    let start = curve_at(curve, first);
    let end = curve_at(curve, last);
    let derivative: [f32; 2] = std::array::from_fn(|axis| {
        2.0 * ((1.0 - first) * (curve.control[axis] - curve.start[axis])
            + first * (curve.end[axis] - curve.control[axis]))
    });
    Curve {
        start,
        control: std::array::from_fn(|axis| start[axis] + derivative[axis] * (last - first) * 0.5),
        end,
    }
}

fn curve_split_by_length(curve: Curve, first: f32, last: f32) -> Curve {
    if last <= first + 1e-6 {
        return point_curve(curve_at(curve, first));
    }
    curve_subsection(
        curve,
        parameter_for_curve_length(curve, first),
        parameter_for_curve_length(curve, last),
    )
}

fn chain_sample(chain: &[Curve], metrics: &ChainMetrics, progress: f32) -> [f32; 2] {
    let progress = progress.rem_euclid(1.0);
    let (index, parameter) = metrics.parameter_after(progress * metrics.total);
    curve_at(
        chain[index],
        parameter_for_curve_length(chain[index], parameter),
    )
}

fn best_chain_offset(from: &[Curve], to: &[Curve]) -> f32 {
    let from_metrics = ChainMetrics::new(from);
    let to_metrics = ChainMetrics::new(to);
    let samples = from.len().max(to.len()).clamp(16, 64);
    (0..samples)
        .map(|offset| offset as f32 / samples as f32)
        .min_by(|first, second| {
            chain_offset_score(from, to, &from_metrics, &to_metrics, *first).total_cmp(
                &chain_offset_score(from, to, &from_metrics, &to_metrics, *second),
            )
        })
        .unwrap_or(0.0)
}

fn chain_offset_score(
    from: &[Curve],
    to: &[Curve],
    from_metrics: &ChainMetrics,
    to_metrics: &ChainMetrics,
    offset: f32,
) -> f32 {
    const SAMPLES: usize = 32;
    (0..SAMPLES)
        .map(|index| {
            let progress = index as f32 / SAMPLES as f32;
            let from = chain_sample(from, from_metrics, progress);
            let to = chain_sample(to, to_metrics, progress + offset);
            let delta = [to[0] - from[0], to[1] - from[1]];
            delta[0] * delta[0] + delta[1] * delta[1]
        })
        .sum()
}

fn rotate_chain(chain: &[Curve], progress: f32) -> Vec<Curve> {
    let metrics = ChainMetrics::new(chain);
    let progress = progress.rem_euclid(1.0);
    if progress <= f32::EPSILON {
        return chain.to_vec();
    }
    let (index, parameter) = metrics.parameter_after(progress * metrics.total);
    if parameter <= f32::EPSILON {
        return chain
            .iter()
            .cycle()
            .skip(index)
            .take(chain.len())
            .copied()
            .collect();
    }
    let curve = chain[index];
    let parameter = parameter_for_curve_length(curve, parameter);
    let [first, second] = [
        curve_subsection(curve, 0.0, parameter),
        curve_subsection(curve, parameter, 1.0),
    ];
    let mut rotated = Vec::with_capacity(chain.len() + 1);
    rotated.push(second);
    rotated.extend_from_slice(&chain[index + 1..]);
    rotated.extend_from_slice(&chain[..index]);
    rotated.push(first);
    rotated
}

fn parameter_for_curve_length(curve: Curve, progress: f32) -> f32 {
    if progress <= 0.0 {
        return 0.0;
    }
    if progress >= 1.0 {
        return 1.0;
    }
    let wanted = curve_length(curve) * progress;
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..20 {
        let middle = (low + high) * 0.5;
        if curve_length(curve_subsection(curve, 0.0, middle)) < wanted {
            low = middle;
        } else {
            high = middle;
        }
    }
    (low + high) * 0.5
}

fn common_boundaries(first: &ChainMetrics, second: &ChainMetrics) -> Vec<f32> {
    let mut boundaries = first
        .normalized_boundaries()
        .chain(second.normalized_boundaries())
        .collect::<Vec<_>>();
    boundaries.sort_by(f32::total_cmp);
    boundaries.dedup_by(|a, b| (*a - *b).abs() <= 1e-5);
    boundaries
}

fn split_chain(chain: &[Curve], metrics: &ChainMetrics, boundaries: &[f32]) -> Vec<Curve> {
    boundaries
        .windows(2)
        .map(|range| {
            let start = range[0] * metrics.total;
            let end = range[1] * metrics.total;
            let (index, first) = metrics.parameter_after(start);
            let curve_start = metrics.cumulative[index] - metrics.lengths[index];
            let last = if metrics.lengths[index] > f32::EPSILON {
                ((end - curve_start) / metrics.lengths[index]).clamp(0.0, 1.0)
            } else {
                1.0
            };
            curve_split_by_length(chain[index], first, last)
        })
        .collect()
}

fn distance(first: [f32; 2], second: [f32; 2]) -> f32 {
    let delta = [first[0] - second[0], first[1] - second[1]];
    delta[0].hypot(delta[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VectorVertexBuilder;

    /// windfoil.wgsl の `morph_pair_curve` と同じ規則で、片側の連鎖から index j の曲線を取り出す。
    fn pair_curve(
        chain: &[Curve],
        other_count: usize,
        j: usize,
        pairing: MorphPairing,
        fallback: [f32; 2],
    ) -> Curve {
        let point = |point: [f32; 2]| Curve {
            start: point,
            control: point,
            end: point,
        };
        let count = chain.len();
        if count == 0 {
            return point(fallback);
        }
        let center = |curve: &Curve| {
            std::array::from_fn(|axis| {
                (curve.start[axis] + curve.control[axis] + curve.end[axis]) / 3.0
            })
        };
        let longest = count.max(other_count);
        if count == longest {
            return chain[j];
        }
        match pairing {
            MorphPairing::Proportional => {
                let k = j * count / longest;
                if j == 0 || k != (j - 1) * count / longest {
                    chain[k]
                } else {
                    point(center(&chain[k]))
                }
            }
            MorphPairing::TailPadding => {
                if j < count {
                    chain[j]
                } else {
                    point(center(&chain[count - 1]))
                }
            }
        }
    }

    fn morph(from: &[Curve], to: &[Curve], t: f32, pairing: MorphPairing) -> Vec<Curve> {
        let mix = |a: [f32; 2], b: [f32; 2]| {
            std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * t)
        };
        let center = |curves: &[Curve]| curves.first().map_or([0.0; 2], |curve| curve.start);
        (0..from.len().max(to.len()))
            .map(|j| {
                let a = pair_curve(from, to.len(), j, pairing, center(to));
                let b = pair_curve(to, from.len(), j, pairing, center(from));
                Curve {
                    start: mix(a.start, b.start),
                    control: mix(a.control, b.control),
                    end: mix(a.end, b.end),
                }
            })
            .collect()
    }

    fn assert_closed_chain(curves: &[Curve]) {
        for index in 0..curves.len() {
            let next = curves[(index + 1) % curves.len()].start;
            let end = curves[index].end;
            assert!(
                (end[0] - next[0]).abs() < 1e-4 && (end[1] - next[1]).abs() < 1e-4,
                "curve {index} ends at {end:?} but next starts at {next:?}"
            );
        }
    }

    fn close_pairing_gaps(curves: &[Curve]) -> Vec<Curve> {
        let line = |start: [f32; 2], end: [f32; 2]| Curve {
            start,
            control: std::array::from_fn(|axis| (start[axis] + end[axis]) * 0.5),
            end,
        };
        curves
            .iter()
            .enumerate()
            .flat_map(|(index, curve)| {
                let next = curves[(index + 1) % curves.len()].start;
                [*curve, line(curve.end, next)]
            })
            .collect()
    }

    fn polygon(builder: &mut VectorVertexBuilder, points: &[[f32; 2]]) {
        builder.move_to(points[0][0], points[0][1]);
        for point in &points[1..] {
            builder.line_to(point[0], point[1]);
        }
        builder.close();
    }

    fn signed_area(curves: &[Curve]) -> f32 {
        let mut area = 0.0;
        for curve in curves {
            let mut previous = curve.start;
            for step in 1..=256 {
                let point = curve_at(*curve, step as f32 / 256.0);
                area += previous[0] * point[1] - point[0] * previous[1];
                previous = point;
            }
        }
        area * 0.5
    }

    fn glyph_with_two_contours_raw() -> Vec<Curve> {
        let mut builder = VectorVertexBuilder::new();
        polygon(
            &mut builder,
            &[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]],
        );
        polygon(
            &mut builder,
            &[[1.0, 1.0], [1.0, 3.0], [3.0, 3.0], [3.0, 1.0]],
        );
        builder.build().curves()
    }

    fn glyph_with_two_contours() -> Vec<Curve> {
        chain(&glyph_with_two_contours_raw())
    }

    fn triangle_raw() -> Vec<Curve> {
        let mut builder = VectorVertexBuilder::new();
        builder.move_to(0.0, 0.0);
        builder.line_to(2.0, 0.0);
        builder.quad_to(3.0, 1.0, 1.0, 2.0);
        builder.close();
        builder.build().curves()
    }

    fn triangle() -> Vec<Curve> {
        chain(&triangle_raw())
    }

    #[test]
    fn endpoints_reproduce_closed_non_degenerate_chains() {
        let from = triangle();
        let to = glyph_with_two_contours();
        assert_ne!(from.len(), to.len());
        for pairing in [MorphPairing::Proportional, MorphPairing::TailPadding] {
            for (morphed, expected) in [
                (morph(&from, &to, 0.0, pairing), &from),
                (morph(&from, &to, 1.0, pairing), &to),
                (morph(&to, &from, 0.0, pairing), &to),
                (morph(&to, &from, 1.0, pairing), &from),
            ] {
                let non_degenerate: Vec<_> = morphed
                    .into_iter()
                    .filter(|curve| curve.start != curve.end || curve.control != curve.end)
                    .collect();
                assert_closed_chain(&non_degenerate);
                assert_eq!(non_degenerate, *expected);
            }
        }
    }

    #[test]
    fn endpoints_of_morph_reproduce_both_glyphs() {
        let from = triangle();
        let to = glyph_with_two_contours();
        for pairing in [MorphPairing::Proportional, MorphPairing::TailPadding] {
            let start = morph(&from, &to, 0.0, pairing);
            let non_degenerate: Vec<_> = start
                .into_iter()
                .filter(|curve| curve.start != curve.end || curve.control != curve.end)
                .collect();
            assert_eq!(non_degenerate, from);
            assert_eq!(morph(&from, &to, 1.0, pairing), to);
        }
    }

    #[test]
    fn proportional_pairing_spreads_degenerate_curves() {
        let from = triangle();
        let to = glyph_with_two_contours();
        let start = morph(&from, &to, 0.0, MorphPairing::Proportional);
        let degenerate: Vec<_> = start
            .iter()
            .map(|curve| curve.start == curve.end && curve.control == curve.end)
            .collect();
        // 先頭と末尾にまとまらず、元の曲線の間に挟まる
        assert!(!degenerate[0]);
        assert!(degenerate.windows(2).any(|pair| pair == [true, false]));
    }

    #[test]
    fn closing_pairing_gaps_preserves_a_closed_path_during_morph() {
        let from = triangle();
        let to = glyph_with_two_contours();
        for pairing in [MorphPairing::Proportional, MorphPairing::TailPadding] {
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                assert_closed_chain(&close_pairing_gaps(&morph(&from, &to, t, pairing)));
                assert_closed_chain(&close_pairing_gaps(&morph(&to, &from, t, pairing)));
            }
        }
    }

    #[test]
    fn degenerate_curves_use_their_corresponding_curve_centroid() {
        let curve = Curve {
            start: [0.0, 0.0],
            control: [3.0, 6.0],
            end: [9.0, 3.0],
        };
        let center = [4.0, 3.0];

        for pairing in [MorphPairing::Proportional, MorphPairing::TailPadding] {
            let degenerate = pair_curve(std::slice::from_ref(&curve), 3, 2, pairing, center);
            assert_eq!(degenerate.start, center);
            assert_eq!(degenerate.control, center);
            assert_eq!(degenerate.end, center);
        }
    }

    #[test]
    fn morph_from_empty_glyph_grows_from_a_point() {
        let to = glyph_with_two_contours();
        for t in [0.0, 0.5, 1.0] {
            assert_closed_chain(&morph(&[], &to, t, MorphPairing::Proportional));
        }
    }

    #[test]
    fn cpu_pairing_matches_curve_counts_and_closes_both_chains() {
        let from = triangle_raw();
        let to = glyph_with_two_contours_raw();
        let (from, to) = pair_chains_on_cpu(&from, &to);

        assert_eq!(from.len(), to.len());
        assert_closed_chain(&from);
        assert_closed_chain(&to);
        let from_area = signed_area(&from);
        let expected_from_area = signed_area(&triangle_raw());
        let to_area = signed_area(&to);
        let expected_to_area = signed_area(&glyph_with_two_contours_raw());
        assert!(
            (from_area - expected_from_area).abs() < 1e-3,
            "{from_area} != {expected_from_area}"
        );
        assert!(
            (to_area - expected_to_area).abs() < 1e-3,
            "{to_area} != {expected_to_area}"
        );
    }

    #[test]
    fn cpu_pairing_uses_arc_length_endpoints() {
        let from = triangle_raw();
        let to = glyph_with_two_contours_raw();
        let (paired_from, paired_to) = pair_chains_on_cpu(&from, &to);

        for curves in [&paired_from, &paired_to] {
            for curve in curves {
                assert!(
                    curve
                        .start
                        .iter()
                        .chain(&curve.end)
                        .all(|value| value.is_finite())
                );
            }
        }
        assert_eq!(
            morph(&paired_from, &paired_to, 0.0, MorphPairing::Proportional),
            paired_from
        );
        assert_eq!(
            morph(&paired_from, &paired_to, 1.0, MorphPairing::Proportional),
            paired_to
        );
    }

    #[test]
    fn cpu_pairing_rotates_the_target_to_the_matching_start_point() {
        let mut builder = VectorVertexBuilder::new();
        polygon(
            &mut builder,
            &[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]],
        );
        let original = builder.build().curves();
        let rotated = original
            .iter()
            .cycle()
            .skip(2)
            .take(original.len())
            .copied()
            .collect::<Vec<_>>();

        let (from, to) = pair_chains_on_cpu(&original, &rotated);
        assert_eq!(from, to);
    }

    #[test]
    fn cpu_pairing_preserves_a_non_empty_glyph_when_the_other_is_empty() {
        let raw = glyph_with_two_contours_raw();
        let (from, to) = pair_chains_on_cpu(&[], &raw);

        assert_eq!(from.len(), to.len());
        assert!(
            from.iter()
                .all(|curve| { curve.start == curve.control && curve.control == curve.end })
        );
        assert_eq!(to, chain(&raw));
    }
}
