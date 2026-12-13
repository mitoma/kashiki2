use std::sync::{Arc, OnceLock};

use font_collector::FontData;
use harfrust::{Buffer, Direction, Font, ShapeOptions, ShaperFont, shape};
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    instance::{LocationRef, Size},
    outline::DrawSettings,
};
use ttf_overlap_remover::OverlapRemoveOutlineBuilder;

use crate::{
    char_width_calcurator::CharWidth,
    debug_mode::DEBUG_FLAGS,
    errors::FontRasterizerError,
    straighten_outline_builder::StraightenOutlineBuilder,
    vector_vertex::{CoordinateSystem, VectorVertex, VectorVertexBuilder, VertexBuilderOptions},
};

pub(crate) struct FontFaceData<'a> {
    harfrust: &'a Font,
    skrifa: FontRef<'a>,
    location: skrifa::instance::Location,
    remove_overlap: bool,
}

pub(crate) struct FontVertexConverter {
    fonts: Arc<Vec<FontData>>,
    ascii_override_font: Option<FontData>,
    shaping_fonts: Vec<OnceLock<Option<Font>>>,
    ascii_shaping_font: OnceLock<Option<Font>>,
    #[cfg(all(feature = "cache", not(target_arch = "wasm32")))]
    cache: Option<crate::glyph_cache::GlyphCache>,
}

impl FontVertexConverter {
    pub(crate) fn new(fonts: Arc<Vec<FontData>>, ascii_override_font: Option<FontData>) -> Self {
        #[cfg(all(feature = "cache", not(target_arch = "wasm32")))]
        let cache = crate::glyph_cache::GlyphCache::open(&fonts, ascii_override_font.as_ref());
        let shaping_fonts = fonts.iter().map(|_| OnceLock::new()).collect();
        Self {
            fonts,
            ascii_override_font,
            shaping_fonts,
            ascii_shaping_font: OnceLock::new(),
            #[cfg(all(feature = "cache", not(target_arch = "wasm32")))]
            cache,
        }
    }

    fn is_remove_outline_fontname(fontname: &str) -> bool {
        // Noto 系の文字を全部オーバーラップ除去対象にしてみる
        fontname.contains("Noto")
    }

    fn font_data_to_font_face<'a>(
        font_data: &'a FontData,
        harfrust: &'a Font,
    ) -> Option<FontFaceData<'a>> {
        let skrifa = FontRef::from_index(&font_data.binary, font_data.index).ok()?;

        // variable font の際に wght を Noto 系の Regular で指定されがちな 400 に指定する
        // なぜなら、デフォルトだと 100 になってしまっておりやたら細くなってしまうからだ
        // TODO 固定の指定ではなくて柔軟に、wght 以外のタグに指定できるようにしていく必要がある
        let axes = skrifa.axes();
        let location = if axes.iter().any(|a| a.tag() == skrifa::Tag::new(b"wght")) {
            for axis in axes.iter() {
                log::debug!("variation: {}={}", axis.tag(), axis.default_value());
            }
            log::debug!("set weight");
            axes.location([("wght", 400.0f32)])
        } else {
            axes.location::<&[(&str, f32)]>(&[])
        };

        Some(FontFaceData {
            harfrust,
            skrifa,
            location,
            remove_overlap: Self::is_remove_outline_fontname(&font_data.font_name),
        })
    }

    fn font_faces(&'_ self) -> impl Iterator<Item = FontFaceData<'_>> {
        self.fonts
            .iter()
            .zip(&self.shaping_fonts)
            .filter_map(|(data, font)| {
                let font = font.get_or_init(|| Font::new(data.binary.clone(), data.index));
                Self::font_data_to_font_face(data, font.as_ref()?)
            })
    }

    fn ascii_override_font_face(&'_ self) -> Option<FontFaceData<'_>> {
        self.ascii_override_font.as_ref().and_then(|data| {
            let font = self
                .ascii_shaping_font
                .get_or_init(|| Font::new(data.binary.clone(), data.index));
            Self::font_data_to_font_face(data, font.as_ref()?)
        })
    }

    fn glyph_ids_for_font_face(ff: &FontFaceData, c: char) -> Option<CharGlyphIds> {
        let horizontal_glyph_id = ff.skrifa.charmap().map(c)?;
        let mut buf = Buffer::new();
        buf.set_direction(Direction::TopToBottom);
        buf.push_str(&c.to_string());
        let shaper_font = ShaperFont::new(ff.harfrust);
        shape(&shaper_font, &mut buf, ShapeOptions::default()).unwrap();
        //let vertical_glyph_buffer = buf;
        let vertical_glyph_id = GlyphId::new(buf.glyph_infos()[0].glyph_id);
        let vertical_glyph_id = if horizontal_glyph_id == vertical_glyph_id {
            None
        } else {
            Some(vertical_glyph_id)
        };
        Some(CharGlyphIds {
            horizontal_glyph_id,
            vertical_glyph_id,
        })
    }

    fn get_face_and_glyph_ids(
        &'_ self,
        c: char,
    ) -> Result<(FontFaceData<'_>, CharGlyphIds), FontRasterizerError> {
        if c.is_ascii()
            && let Some(ff) = self.ascii_override_font_face()
            && let Some(ids) = Self::glyph_ids_for_font_face(&ff, c)
        {
            return Ok((ff, ids));
        }

        for ff in self.font_faces() {
            if let Some(ids) = Self::glyph_ids_for_font_face(&ff, c) {
                return Ok((ff, ids));
            }
        }
        Err(FontRasterizerError::GlyphNotFound(c))
    }

    pub(crate) fn convert(
        &self,
        c: char,
        width: CharWidth,
    ) -> Result<GlyphVertex, FontRasterizerError> {
        self.convert_chars(&[(c, width)])
            .pop()
            .expect("one character")
    }

    pub(crate) fn convert_chars(
        &self,
        chars: &[(char, CharWidth)],
    ) -> Vec<Result<GlyphVertex, FontRasterizerError>> {
        cfg_if::cfg_if! {
            if #[cfg(all(feature = "cache", not(target_arch = "wasm32")))] {
                let result = match &self.cache {
                    Some(cache) => {
                        let mut missing = Vec::new();
                        let result = cache
                            .get_many(chars)
                            .into_iter()
                            .zip(chars)
                            .enumerate()
                            .map(|(i, (cached, &(c, width)))| {
                                cached.map(Ok).unwrap_or_else(|| {
                                    missing.push(i);
                                    self.convert_inner(c, width)
                                })
                            })
                            .collect::<Vec<_>>();
                        cache.set_many(
                            missing.into_iter().filter_map(|i| result[i].as_ref().ok()),
                        );
                        result
                    }
                    None => self.convert_chars_uncached(chars),
                };
            } else {
                let result = self.convert_chars_uncached(chars);
            }
        }
        result
            .into_iter()
            .zip(chars)
            .map(|(glyph, &(_, width))| glyph.map(|g| g.rotate_vertical_if_narrow(width)))
            .collect()
    }

    fn convert_chars_uncached(
        &self,
        chars: &[(char, CharWidth)],
    ) -> Vec<Result<GlyphVertex, FontRasterizerError>> {
        chars
            .iter()
            .map(|&(c, width)| self.convert_inner(c, width))
            .collect()
    }

    fn convert_inner(&self, c: char, width: CharWidth) -> Result<GlyphVertex, FontRasterizerError> {
        let (
            ff,
            CharGlyphIds {
                horizontal_glyph_id,
                vertical_glyph_id,
            },
        ) = self.get_face_and_glyph_ids(c)?;
        let h_vertex = GlyphVertexBuilder::new().build(horizontal_glyph_id, width, &ff)?;
        let v_vertex = vertical_glyph_id.and_then(|vertical_glyph_id| {
            GlyphVertexBuilder::new()
                .build(vertical_glyph_id, width, &ff)
                .ok()
        });
        Ok(GlyphVertex {
            c,
            h_vertex,
            v_vertex,
        })
    }
}

impl GlyphVertex {
    /// 縦書きで横倒しにする文字幅なら、縦書き用の頂点を回転済みのものに置き換える。
    /// インスタンス側で回転すると、シェーダーのモーションがグリフの局所座標で
    /// かかるため、他の文字とモーションの向きが揃わなくなる。
    /// キャッシュは文字単位なので、文字幅に依存するこの変換はキャッシュの外で行う。
    fn rotate_vertical_if_narrow(mut self, width: CharWidth) -> Self {
        let rotate = match width {
            CharWidth::Regular => true,
            CharWidth::Wide => false,
            CharWidth::Proportional(width) => width < 1.0,
        };
        if rotate {
            let upright = self.v_vertex.as_ref().unwrap_or(&self.h_vertex);
            self.v_vertex = Some(upright.rotated_clockwise());
        }
        self
    }
}

struct CharGlyphIds {
    horizontal_glyph_id: GlyphId,
    vertical_glyph_id: Option<GlyphId>,
}

/// FontVertexConverter の動作確認用に、指定した文字のグリフを VectorVertex に変換する。
/// 横書き用の頂点と、縦書き用の頂点（縦書き用グリフ、または横倒しにする文字の回転済みグリフ）を返す。
pub fn convert_char_to_vector_vertices(
    fonts: Arc<Vec<FontData>>,
    ascii_override_font: Option<FontData>,
    c: char,
    width: CharWidth,
) -> Result<(VectorVertex, Option<VectorVertex>), FontRasterizerError> {
    let converter = FontVertexConverter::new(fonts, ascii_override_font);
    let glyph = converter.convert(c, width)?;
    Ok((glyph.h_vertex, glyph.v_vertex))
}

#[derive(Debug)]
pub(crate) struct GlyphVertex {
    pub(crate) c: char,
    pub(crate) h_vertex: VectorVertex,
    pub(crate) v_vertex: Option<VectorVertex>,
}

pub struct GlyphVertexBuilder {}

impl GlyphVertexBuilder {
    pub(crate) fn new() -> Self {
        Self {}
    }

    pub(crate) fn build(
        self,
        glyph_id: GlyphId,
        _width: CharWidth,
        ff: &FontFaceData,
    ) -> Result<VectorVertex, FontRasterizerError> {
        let builder = VectorVertexBuilder::new();
        let location_ref = LocationRef::from(&ff.location);

        let metrics = ff.skrifa.metrics(Size::unscaled(), location_ref);
        let glyph_metrics = ff.skrifa.glyph_metrics(Size::unscaled(), location_ref);

        let rect_em = metrics.units_per_em as f32;
        let center_x = glyph_metrics.advance_width(glyph_id).unwrap_or(0.0) / 2.0;
        let center_y = metrics
            .cap_height
            .or(metrics.x_height)
            .unwrap_or(rect_em * 0.8)
            / 2.0;

        let mut builder = builder.with_options(VertexBuilderOptions::new(
            [center_x, center_y],
            rect_em,
            CoordinateSystem::Font,
            None,
        ));

        let draw_settings = DrawSettings::unhinted(Size::unscaled(), location_ref);
        let outlines = ff.skrifa.outline_glyphs();
        let outline_glyph = outlines
            .get(glyph_id)
            .ok_or(FontRasterizerError::NoOutlineGlyph(glyph_id))?;

        if ff.remove_overlap {
            let mut overlap_builder = OverlapRemoveOutlineBuilder::default();
            outline_glyph
                .draw(draw_settings, &mut overlap_builder)
                .map_err(|_| FontRasterizerError::NoOutlineGlyph(glyph_id))?;
            let mut straighten_builder = StraightenOutlineBuilder::new();
            overlap_builder.outline(&mut straighten_builder);
            straighten_builder.outline(&mut builder);
        } else {
            let mut straighten_builder = StraightenOutlineBuilder::new();
            outline_glyph
                .draw(draw_settings, &mut straighten_builder)
                .map_err(|_| FontRasterizerError::NoOutlineGlyph(glyph_id))?;
            straighten_builder.outline(&mut builder);
        }

        if DEBUG_FLAGS.show_glyph_outline {
            if let Some(global) = metrics.bounds {
                builder.move_to(global.x_min, global.y_min);
                builder.line_to(global.x_max, global.y_min);
                builder.line_to(global.x_max, global.y_max);
                builder.line_to(global.x_min, global.y_max);
                builder.line_to(global.x_min, global.y_min);
            }
            if let Some(rect) = glyph_metrics.bounds(glyph_id) {
                builder.move_to(rect.x_min, rect.y_min);
                builder.line_to(rect.x_max, rect.y_min);
                builder.line_to(rect.x_max, rect.y_max);
                builder.line_to(rect.x_min, rect.y_max);
                builder.line_to(rect.x_min, rect.y_min);
            }
            let x = center_x;
            let y = center_y;
            builder.move_to(x - 100.0, y);
            builder.line_to(x, y + 100.0);
            builder.line_to(x + 100.0, y);
            builder.line_to(x, y - 100.0);
            builder.line_to(x - 100.0, y);
        }

        Ok(builder.build())
    }
}

#[cfg(test)]
mod test {
    use std::sync::Arc;

    use font_collector::FontCollector;

    use super::FontVertexConverter;

    const FONT_DATA: &[u8] = include_bytes!("../../fonts/BIZUDMincho-Regular.ttf");
    const EMOJI_FONT_DATA: &[u8] = include_bytes!("../../fonts/NotoEmoji-Regular.ttf");

    #[cfg(all(feature = "cache", not(target_arch = "wasm32")))]
    #[test]
    fn cached_characters_skip_conversion_after_reopen() {
        use crate::{char_width_calcurator::CharWidth, glyph_cache::GlyphCache};
        use std::{sync::OnceLock, time::Instant};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("glyph.redb");
        let font = FontCollector::default()
            .convert_font(FONT_DATA.to_vec(), None)
            .unwrap();
        let new_converter = || FontVertexConverter {
            fonts: Arc::new(vec![font.clone()]),
            ascii_override_font: None,
            shaping_fonts: vec![OnceLock::new()],
            ascii_shaping_font: OnceLock::new(),
            cache: Some(GlyphCache::open_path(&path).unwrap()),
        };
        let chars = ('!'..='~')
            .chain("あいうえおアイウエオ。「」、ー亜腕漢字日本語".chars())
            .map(|c| (c, CharWidth::Regular))
            .collect::<Vec<_>>();
        let converter = new_converter();
        let started = Instant::now();
        let cold = converter
            .convert_chars(&chars)
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let cold_time = started.elapsed();
        assert!(converter.shaping_fonts[0].get().is_some());
        drop(converter);

        let converter = new_converter();
        let started = Instant::now();
        let warm = converter
            .convert_chars(&chars)
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let warm_time = started.elapsed();
        assert!(
            converter.shaping_fonts[0].get().is_none(),
            "cache hits must not initialize the font shaper"
        );
        for (cold, warm) in cold.iter().zip(warm) {
            assert_eq!(cold.c, warm.c);
            assert_eq!(cold.h_vertex.curves(), warm.h_vertex.curves());
            assert_eq!(
                cold.v_vertex.as_ref().map(|v| v.curves()),
                warm.v_vertex.as_ref().map(|v| v.curves())
            );
        }
        println!(
            "{} glyphs: cold={cold_time:?}, warm={warm_time:?}",
            chars.len()
        );
        let mixed = converter.convert_chars(&[('A', CharWidth::Regular), ('新', CharWidth::Wide)]);
        assert!(mixed.iter().all(Result::is_ok));
        assert!(converter.shaping_fonts[0].get().is_some());
    }

    #[test]
    fn narrow_chars_get_rotated_vertical_glyph() {
        use crate::char_width_calcurator::CharWidth;

        let font = FontCollector::default()
            .convert_font(FONT_DATA.to_vec(), None)
            .unwrap();
        let converter = FontVertexConverter::new(Arc::new(vec![font]), None);
        let rotated = |c: char| {
            let glyph = converter.convert(c, CharWidth::Regular).unwrap();
            let expected = glyph
                .h_vertex
                .curves()
                .into_iter()
                .map(|curve| curve.points().map(|[x, y]| [y, -x]))
                .collect::<Vec<_>>();
            let actual = glyph
                .v_vertex
                .unwrap()
                .curves()
                .into_iter()
                .map(|curve| curve.points())
                .collect::<Vec<_>>();
            (expected, actual)
        };
        let (expected, actual) = rotated('A');
        assert_eq!(expected, actual);

        assert!(
            converter
                .convert('A', CharWidth::Wide)
                .unwrap()
                .v_vertex
                .is_none()
        );
        assert!(
            converter
                .convert('A', CharWidth::Proportional(1.0))
                .unwrap()
                .v_vertex
                .is_none()
        );
        assert!(
            converter
                .convert('A', CharWidth::Proportional(0.5))
                .unwrap()
                .v_vertex
                .is_some()
        );
    }

    #[test]
    fn get_char_glyph_ids_test() {
        let collector = FontCollector::default();
        let font_binaries = vec![
            collector.convert_font(FONT_DATA.to_vec(), None).unwrap(),
            collector
                .convert_font(EMOJI_FONT_DATA.to_vec(), None)
                .unwrap(),
        ];
        let converter = FontVertexConverter::new(Arc::new(font_binaries), None);

        let cases = vec![
            // 縦書きでも同じグリフが使われる文字
            ('a', false),
            ('あ', false),
            ('🐖', false),
            // 縦書きでは別のグリフが使われる文字
            ('。', true),
            ('「', true),
            ('ー', true),
        ];
        for (c, expected) in cases {
            let (_, ids) = converter
                .get_face_and_glyph_ids(c)
                .expect("get char glyph ids");
            assert_eq!(ids.vertical_glyph_id.is_some(), expected);
        }
    }

    #[test]
    fn font_info_test() {
        use skrifa::{
            FontRef, MetadataProvider,
            instance::{LocationRef, Size},
        };
        let fonts = [
            FontRef::new(FONT_DATA).expect("font from slice"),
            FontRef::new(EMOJI_FONT_DATA).expect("font from slice"),
        ];

        for font in fonts.iter() {
            println!("-----------------");
            let metrics = font.metrics(Size::unscaled(), LocationRef::default());
            if let Some(bounds) = metrics.bounds {
                println!(
                    "global:{:?}, width:{}, height:{}",
                    bounds,
                    bounds.x_max - bounds.x_min,
                    bounds.y_max - bounds.y_min,
                );
            }
            println!(
                "em:{:?}, origin_rect_em: {}, new_rect_em: {}",
                metrics.units_per_em,
                (metrics.units_per_em as f32 / 1024.0).sqrt(),
                (metrics.units_per_em as f32).sqrt()
            );
        }
    }
}
