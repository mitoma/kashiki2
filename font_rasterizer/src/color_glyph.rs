//! COLR カラーグリフを「輪郭 + 単色」のレイヤー列へ平坦化する。
//!
//! Windfoil は 1 回の描画で 1 つの輪郭を 1 色で塗るため、カラー絵文字はレイヤーごとに
//! 描画を重ねて表現する。COLRv0 は単色レイヤーの列なのでそのまま使える。
//! COLRv1 はグラデーションを色の平均で近似し、通常と異なる合成モードの中身は描かない。

use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    color::{Brush, ColorGlyphFormat, ColorPainter, ColorStop, CompositeMode, Transform},
    instance::LocationRef,
    outline::OutlinePen,
    raw::types::BoundingBox,
};

use crate::vector_vertex::VectorVertex;

/// CPAL で前景色（テキスト色）を表すパレット番号。
const FOREGROUND_PALETTE_INDEX: u16 = 0xFFFF;

/// 描画単位となる 1 レイヤー。`color` が None のときはインスタンスの色（テキスト色）で塗る。
#[derive(Debug)]
pub(crate) struct GlyphLayer {
    pub(crate) vertex: VectorVertex,
    pub(crate) color: Option<[f32; 4]>,
}

/// カラーグリフの 1 レイヤーの描き方。`transform` はフォント単位の輪郭に適用する。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LayerPaint {
    pub(crate) glyph_id: GlyphId,
    pub(crate) transform: Transform,
    pub(crate) color: Option<[f32; 4]>,
}

/// グリフが COLR カラーグリフなら、描画順のレイヤー列を返す。
/// グラデーションしか持たない COLRv1 より単色の COLRv0 を優先する。
pub(crate) fn color_layer_paints(
    font: &FontRef,
    location: LocationRef,
    glyph_id: GlyphId,
) -> Option<Vec<LayerPaint>> {
    let glyphs = font.color_glyphs();
    let glyph = glyphs
        .get_with_format(glyph_id, ColorGlyphFormat::ColrV0)
        .or_else(|| glyphs.get_with_format(glyph_id, ColorGlyphFormat::ColrV1))?;
    let palettes = font.color_palettes();
    let palette = palettes
        .get(0)
        .map(|palette| palette.colors().iter().map(to_render_color).collect())
        .unwrap_or_default();
    let mut collector = LayerCollector::new(palette);
    if let Err(e) = glyph.paint(location, &mut collector) {
        log::debug!("カラーグリフの描画手順を解決できません ({glyph_id}): {e:?}");
        return None;
    }
    Some(collector.layers).filter(|layers| !layers.is_empty())
}

/// CPAL の sRGB 色をテーマ色と同じ色空間へ変換する。
fn to_render_color(color: &skrifa::color::Color) -> [f32; 4] {
    let [r, g, b] = crate::color_theme::Color::Custom {
        r: color.red,
        g: color.green,
        b: color.blue,
    }
    .get_color();
    [r, g, b, f32::from(color.alpha) / 255.0]
}

struct LayerCollector {
    palette: Vec<[f32; 4]>,
    transforms: Vec<Transform>,
    /// クリップの入れ子。None はグリフ全体を囲む ClipBox で、塗る範囲には影響しない。
    clips: Vec<Option<(GlyphId, Transform)>>,
    /// SrcOver 以外の合成モードのレイヤーの入れ子の深さ。
    skipped_layers: usize,
    layer_modes: Vec<bool>,
    layers: Vec<LayerPaint>,
}

impl LayerCollector {
    fn new(palette: Vec<[f32; 4]>) -> Self {
        Self {
            palette,
            transforms: vec![Transform::IDENTITY],
            clips: Vec::new(),
            skipped_layers: 0,
            layer_modes: Vec::new(),
            layers: Vec::new(),
        }
    }

    fn current_transform(&self) -> Transform {
        *self.transforms.last().unwrap_or(&Transform::IDENTITY)
    }

    /// パレット色にアルファを掛ける。前景色の場合は None を返す。
    fn palette_color(&self, palette_index: u16, alpha: f32) -> Option<[f32; 4]> {
        if palette_index == FOREGROUND_PALETTE_INDEX {
            return None;
        }
        let [r, g, b, a] = self
            .palette
            .get(usize::from(palette_index))
            .copied()
            .unwrap_or([0.0, 0.0, 0.0, 1.0]);
        Some([r, g, b, a * alpha])
    }

    /// グラデーションを各ストップの色の平均で単色に近似する。
    /// 前景色のストップしかない場合はテキスト色で塗る。
    fn average_color(&self, stops: &[ColorStop]) -> Option<[f32; 4]> {
        let colors: Vec<_> = stops
            .iter()
            .filter_map(|stop| self.palette_color(stop.palette_index, stop.alpha))
            .collect();
        if colors.is_empty() {
            return None;
        }
        let mut sum = [0.0; 4];
        for color in &colors {
            for (total, value) in sum.iter_mut().zip(color) {
                *total += value;
            }
        }
        Some(sum.map(|total| total / colors.len() as f32))
    }
}

impl ColorPainter for LayerCollector {
    fn push_transform(&mut self, transform: Transform) {
        self.transforms.push(self.current_transform() * transform);
    }

    fn pop_transform(&mut self) {
        if self.transforms.len() > 1 {
            self.transforms.pop();
        }
    }

    fn push_clip_glyph(&mut self, glyph_id: GlyphId) {
        self.clips.push(Some((glyph_id, self.current_transform())));
    }

    fn push_clip_box(&mut self, _clip_box: BoundingBox<f32>) {
        self.clips.push(None);
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn fill(&mut self, brush: Brush<'_>) {
        if self.skipped_layers > 0 {
            return;
        }
        // 最も内側のグリフのクリップを塗る。グリフのクリップの入れ子（輪郭同士の交差）は扱わない。
        let Some(&(glyph_id, transform)) = self.clips.iter().rev().find_map(Option::as_ref) else {
            return;
        };
        let color = match brush {
            Brush::Solid {
                palette_index,
                alpha,
            } => self.palette_color(palette_index, alpha),
            Brush::LinearGradient { color_stops, .. }
            | Brush::RadialGradient { color_stops, .. }
            | Brush::SweepGradient { color_stops, .. } => self.average_color(color_stops),
        };
        self.layers.push(LayerPaint {
            glyph_id,
            transform,
            color,
        });
    }

    fn push_layer(&mut self, composite_mode: CompositeMode) {
        let skipped = !matches!(composite_mode, CompositeMode::SrcOver);
        self.skipped_layers += usize::from(skipped);
        self.layer_modes.push(skipped);
    }

    fn pop_layer(&mut self) {
        if self.layer_modes.pop() == Some(true) {
            self.skipped_layers -= 1;
        }
    }
}

/// フォント単位の座標にアフィン変換を適用してから別の OutlinePen へ流す。
pub(crate) struct TransformPen<'a, P: OutlinePen> {
    inner: &'a mut P,
    transform: Transform,
}

impl<'a, P: OutlinePen> TransformPen<'a, P> {
    pub(crate) fn new(inner: &'a mut P, transform: Transform) -> Self {
        Self { inner, transform }
    }

    fn map(&self, x: f32, y: f32) -> (f32, f32) {
        self.transform.transform(x, y)
    }
}

impl<P: OutlinePen> OutlinePen for TransformPen<'_, P> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.map(x, y);
        self.inner.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.map(x, y);
        self.inner.line_to(x, y);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (cx0, cy0) = self.map(cx0, cy0);
        let (x, y) = self.map(x, y);
        self.inner.quad_to(cx0, cy0, x, y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (cx0, cy0) = self.map(cx0, cy0);
        let (cx1, cy1) = self.map(cx1, cy1);
        let (x, y) = self.map(x, y);
        self.inner.curve_to(cx0, cy0, cx1, cy1, x, y);
    }

    fn close(&mut self) {
        self.inner.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOR_EMOJI_FONT_DATA: &[u8] = include_bytes!("../../fonts/NotoColorEmoji-COLRv1.ttf");
    const EMOJI_FONT_DATA: &[u8] = include_bytes!("../../fonts/NotoEmoji-Regular.ttf");

    fn paints(data: &[u8], c: char) -> Option<Vec<LayerPaint>> {
        let font = FontRef::new(data).unwrap();
        let glyph_id = font.charmap().map(c).unwrap();
        color_layer_paints(&font, LocationRef::default(), glyph_id)
    }

    #[test]
    fn colrv1_solid_glyph_becomes_colored_layers() {
        let layers = paints(COLOR_EMOJI_FONT_DATA, '🐖').unwrap();
        assert!(layers.len() > 1);
        assert!(layers.iter().all(|layer| layer.color.is_some()));
    }

    #[test]
    fn colrv1_gradient_is_approximated_by_solid_color() {
        // 🔥 はグラデーションだけで描かれている
        let layers = paints(COLOR_EMOJI_FONT_DATA, '🔥').unwrap();
        assert!(!layers.is_empty());
        for layer in layers {
            let color = layer.color.unwrap();
            assert!(color.iter().all(|value| (0.0..=1.0).contains(value)));
        }
    }

    #[test]
    fn monochrome_font_has_no_color_layers() {
        assert!(paints(EMOJI_FONT_DATA, '🐖').is_none());
    }

    #[test]
    fn non_src_over_layers_are_skipped() {
        let mut collector = LayerCollector::new(vec![[1.0, 0.0, 0.0, 1.0]]);
        collector.push_clip_glyph(GlyphId::new(1));
        collector.push_layer(CompositeMode::Multiply);
        collector.fill(Brush::Solid {
            palette_index: 0,
            alpha: 1.0,
        });
        collector.pop_layer();
        collector.fill(Brush::Solid {
            palette_index: FOREGROUND_PALETTE_INDEX,
            alpha: 1.0,
        });
        assert_eq!(
            collector.layers,
            vec![LayerPaint {
                glyph_id: GlyphId::new(1),
                transform: Transform::IDENTITY,
                color: None,
            }]
        );
    }
}
