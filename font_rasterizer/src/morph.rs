//! 2 つのグリフの輪郭を GPU 上で補間するモーフィングの設定。
//!
//! 各グリフは登録時にパスごとの曲線範囲を保存する (`windfoil::morph_paths`)。
//! シェーダーはパスの登場順で対応させ、各パス内の曲線を index の規則 ([`MorphPairing`]) で対応付け、
//! イージング済みの進行度で制御点を線形補間する。ペアごとの CPU 前処理はない。

use web_time::Duration;

use crate::motion::MotionFlags;

/// 対応するパス内で、曲線数が少ない側を多い側の index へ対応付ける規則。
///
/// 足りない分は、対応元の曲線の重心に潰れた曲線
/// (始点 = 制御点 = 終点) で埋める。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MorphPairing {
    /// index j を floor(j * 少ない側の曲線数 / 多い側の曲線数) の曲線へ対応付ける。
    /// 潰れた曲線がパス全体に散らばるので、変形が一か所に偏りにくい。
    #[default]
    Proportional,
    /// 少ない側の曲線を先頭から順に使い、足りない分は最後の曲線の制御点重心で埋める。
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
    use crate::{
        VectorVertexBuilder, vector_vertex::QuadraticCurve as Curve, windfoil::morph_paths,
    };

    /// windfoil.wgsl の `morph_pair_curve` と同じ規則で、片側のパスから index j の曲線を取り出す。
    fn pair_curve(
        path: &[Curve],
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
        let count = path.len();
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
            return path[j];
        }
        match pairing {
            MorphPairing::Proportional => {
                let k = j * count / longest;
                if j == 0 || k != (j - 1) * count / longest {
                    path[k]
                } else {
                    point(center(&path[k]))
                }
            }
            MorphPairing::TailPadding => {
                if j < count {
                    path[j]
                } else {
                    point(center(&path[count - 1]))
                }
            }
        }
    }

    fn morph_path(from: &[Curve], to: &[Curve], t: f32, pairing: MorphPairing) -> Vec<Curve> {
        let mix = |a: [f32; 2], b: [f32; 2]| {
            std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * t)
        };
        let start = |path: &[Curve]| path.first().map_or([0.0; 2], |curve| curve.start);
        (0..from.len().max(to.len()))
            .map(|j| {
                let a = pair_curve(from, to.len(), j, pairing, start(to));
                let b = pair_curve(to, from.len(), j, pairing, start(from));
                Curve {
                    start: mix(a.start, b.start),
                    control: mix(a.control, b.control),
                    end: mix(a.end, b.end),
                }
            })
            .collect()
    }

    fn morph_glyph(
        from: &[Vec<Curve>],
        to: &[Vec<Curve>],
        t: f32,
        pairing: MorphPairing,
    ) -> Vec<Vec<Curve>> {
        (0..from.len().max(to.len()))
            .map(|index| {
                let before = from.get(index).map(Vec::as_slice).unwrap_or(&[]);
                let after = to.get(index).map(Vec::as_slice).unwrap_or(&[]);
                morph_path(before, after, t, pairing)
            })
            .collect()
    }

    fn assert_closed_path(curves: &[Curve]) {
        if curves.is_empty() {
            return;
        }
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

    fn to_paths(builder: VectorVertexBuilder) -> Vec<Vec<Curve>> {
        let (curves, ranges) = morph_paths(&builder.build().curves());
        ranges
            .iter()
            .map(|range| {
                let start = range.curve_offset as usize;
                curves[start..start + range.curve_count as usize].to_vec()
            })
            .collect()
    }

    fn glyph_with_two_paths() -> Vec<Vec<Curve>> {
        let mut builder = VectorVertexBuilder::new();
        polygon(
            &mut builder,
            &[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]],
        );
        polygon(
            &mut builder,
            &[[1.0, 1.0], [1.0, 3.0], [3.0, 3.0], [3.0, 1.0]],
        );
        to_paths(builder)
    }

    fn triangle() -> Vec<Vec<Curve>> {
        let mut builder = VectorVertexBuilder::new();
        builder.move_to(0.0, 0.0);
        builder.line_to(2.0, 0.0);
        builder.quad_to(3.0, 1.0, 1.0, 2.0);
        builder.close();
        to_paths(builder)
    }

    fn visible_paths(paths: Vec<Vec<Curve>>) -> Vec<Vec<Curve>> {
        paths
            .into_iter()
            .map(|path| {
                path.into_iter()
                    .filter(|curve| curve.start != curve.end || curve.control != curve.end)
                    .collect()
            })
            .collect()
    }

    #[test]
    fn endpoints_reproduce_each_closed_non_degenerate_path() {
        let from = triangle();
        let to = glyph_with_two_paths();
        assert_ne!(from.len(), to.len());
        for pairing in [MorphPairing::Proportional, MorphPairing::TailPadding] {
            for (morphed, expected) in [
                (morph_glyph(&from, &to, 0.0, pairing), &from),
                (morph_glyph(&from, &to, 1.0, pairing), &to),
                (morph_glyph(&to, &from, 0.0, pairing), &to),
                (morph_glyph(&to, &from, 1.0, pairing), &from),
            ] {
                let visible = visible_paths(morphed);
                for path in visible.iter().filter(|path| !path.is_empty()) {
                    assert_closed_path(path);
                }
                assert_eq!(
                    visible
                        .into_iter()
                        .filter(|path| !path.is_empty())
                        .collect::<Vec<_>>(),
                    *expected
                );
            }
        }
    }

    #[test]
    fn paths_are_paired_by_appearance_order() {
        let from = triangle();
        let to = glyph_with_two_paths();
        for pairing in [MorphPairing::Proportional, MorphPairing::TailPadding] {
            let middle = morph_glyph(&from, &to, 0.5, pairing);
            assert_eq!(middle.len(), 2);
            assert_eq!(middle[0], morph_path(&from[0], &to[0], 0.5, pairing));
            assert_eq!(middle[1], morph_path(&[], &to[1], 0.5, pairing));
        }
    }

    #[test]
    fn proportional_pairing_spreads_degenerate_curves() {
        let from = triangle();
        let to = glyph_with_two_paths();
        let start = morph_glyph(&from, &to, 0.0, MorphPairing::Proportional);
        let degenerate: Vec<_> = start[0]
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
        let to = glyph_with_two_paths();
        for pairing in [MorphPairing::Proportional, MorphPairing::TailPadding] {
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                for path in morph_glyph(&from, &to, t, pairing) {
                    assert_closed_path(&close_pairing_gaps(&path));
                }
                for path in morph_glyph(&to, &from, t, pairing) {
                    assert_closed_path(&close_pairing_gaps(&path));
                }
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
    fn unmatched_path_morphs_from_its_start_point() {
        let from = triangle();
        let to = glyph_with_two_paths();
        for pairing in [MorphPairing::Proportional, MorphPairing::TailPadding] {
            let start = morph_glyph(&from, &to, 0.0, pairing);
            let expected = to[1][0].start;
            assert!(start[1].iter().all(|curve| {
                curve.start == expected && curve.control == expected && curve.end == expected
            }));

            let end = morph_glyph(&to, &from, 1.0, pairing);
            assert!(end[1].iter().all(|curve| {
                curve.start == to[1][0].start
                    && curve.control == to[1][0].start
                    && curve.end == to[1][0].start
            }));
        }
    }

    #[test]
    fn morph_from_empty_glyph_grows_each_path_from_its_start() {
        let to = glyph_with_two_paths();
        for pairing in [MorphPairing::Proportional, MorphPairing::TailPadding] {
            let start = morph_glyph(&[], &to, 0.0, pairing);
            for (path, expected) in start.iter().zip(&to) {
                assert!(path.iter().all(|curve| {
                    curve.start == expected[0].start
                        && curve.control == expected[0].start
                        && curve.end == expected[0].start
                }));
            }
            for t in [0.25, 0.5, 0.75, 1.0] {
                for path in morph_glyph(&[], &to, t, pairing) {
                    assert_closed_path(&close_pairing_gaps(&path));
                }
            }
        }
    }
}
