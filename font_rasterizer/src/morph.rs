//! 2 つのグリフの輪郭を GPU 上で補間するモーフィングの設定。
//!
//! 各グリフは登録時に、全輪郭を 1 本の閉じた曲線列 (連鎖) にしておく (`windfoil::chain`)。
//! シェーダーは 2 つの連鎖の曲線を index の規則 ([`MorphPairing`]) で対応付け、
//! イージング済みの進行度で制御点を線形補間する。ペアごとの CPU 前処理はない。

use web_time::Duration;

use crate::motion::MotionFlags;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{VectorVertexBuilder, vector_vertex::QuadraticCurve as Curve, windfoil::chain};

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

    fn glyph_with_two_contours() -> Vec<Curve> {
        let mut builder = VectorVertexBuilder::new();
        polygon(
            &mut builder,
            &[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]],
        );
        polygon(
            &mut builder,
            &[[1.0, 1.0], [1.0, 3.0], [3.0, 3.0], [3.0, 1.0]],
        );
        chain(&builder.build().curves())
    }

    fn triangle() -> Vec<Curve> {
        let mut builder = VectorVertexBuilder::new();
        builder.move_to(0.0, 0.0);
        builder.line_to(2.0, 0.0);
        builder.quad_to(3.0, 1.0, 1.0, 2.0);
        builder.close();
        chain(&builder.build().curves())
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
}
