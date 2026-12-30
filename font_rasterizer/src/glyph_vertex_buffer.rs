use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    fmt::Debug,
    rc::Rc,
    sync::Arc,
};

use font_collector::FontData;
use log::debug;
use phisical_layouter::{CharWidthResolver, PhysicalLayoutMode};

use crate::{
    char_width_calcurator::{CharWidth, CharWidthCalculator},
    errors::FontRasterizerError,
    font_converter::{FontVertexConverter, GlyphVertex},
    vector_vertex::QuadraticCurve,
    vector_vertex_buffer::{VectorVertexBuffer, WindfoilGeometry},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Direction {
    #[default]
    Horizontal,
    Vertical,
}

impl Direction {
    pub fn toggle(&self) -> Direction {
        match self {
            Direction::Horizontal => Direction::Vertical,
            Direction::Vertical => Direction::Horizontal,
        }
    }
}

#[derive(Clone)]
pub(crate) enum CpuMorphCache {
    Ready(Rc<CpuMorphPaths>),
    Failed,
}

pub(crate) struct CpuMorphPaths {
    pub(crate) from: wgpu::BindGroup,
    pub(crate) to: wgpu::BindGroup,
}

pub struct GlyphVertexBuffer {
    font_vertex_converter: FontVertexConverter,
    char_width_calculator: Arc<CharWidthCalculator>,

    registerd_chars: HashSet<char>,
    vector_vertex_buffer: VectorVertexBuffer<(char, Direction)>,
    cpu_morph_paths: RefCell<BTreeMap<(char, char, Direction), CpuMorphCache>>,
}

impl GlyphVertexBuffer {
    pub fn new(
        font_binaries: Arc<Vec<FontData>>,
        ascii_override_font: Option<FontData>,
        char_width_calculator: Arc<CharWidthCalculator>,
    ) -> GlyphVertexBuffer {
        let font_vertex_converter = FontVertexConverter::new(font_binaries, ascii_override_font);
        GlyphVertexBuffer {
            font_vertex_converter,
            char_width_calculator,
            registerd_chars: HashSet::new(),
            vector_vertex_buffer: VectorVertexBuffer::new_with_geometry(),
            cpu_morph_paths: RefCell::new(BTreeMap::new()),
        }
    }

    pub fn registerd_chars(&self) -> HashSet<char> {
        self.registerd_chars.clone()
    }

    pub fn restore_device(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<(), FontRasterizerError> {
        let chars = std::mem::take(&mut self.registerd_chars);
        self.vector_vertex_buffer = VectorVertexBuffer::new_with_geometry();
        self.cpu_morph_paths.get_mut().clear();
        self.append_chars(device, queue, chars)
    }

    pub(crate) fn windfoil_draw_info(
        &self,
        c: &char,
        direction: &Direction,
    ) -> Option<&[wgpu::BindGroup]> {
        if *direction == Direction::Vertical
            && let Some(info) = self
                .vector_vertex_buffer
                .windfoil_draw_info(&(*c, Direction::Vertical))
        {
            return Some(info);
        }
        self.vector_vertex_buffer
            .windfoil_draw_info(&(*c, Direction::Horizontal))
    }

    pub(crate) fn windfoil_morph_geometry(
        &self,
        from: char,
        to: char,
        direction: Direction,
    ) -> Option<(&[QuadraticCurve], &[QuadraticCurve])> {
        let from = self.windfoil_geometry(from, direction)?;
        let to = self.windfoil_geometry(to, direction)?;
        let [from] = from else {
            return None;
        };
        let [to] = to else {
            return None;
        };
        if from.layer_color.is_some() || to.layer_color.is_some() {
            return None;
        }
        Some((&from.curves, &to.curves))
    }

    pub(crate) fn cached_cpu_morph_paths(
        &self,
        from: char,
        to: char,
        direction: Direction,
    ) -> Option<CpuMorphCache> {
        self.cpu_morph_paths
            .borrow()
            .get(&(from, to, direction))
            .cloned()
    }

    pub(crate) fn cache_cpu_morph_paths(
        &self,
        from: char,
        to: char,
        direction: Direction,
        paths: CpuMorphCache,
    ) {
        self.cpu_morph_paths
            .borrow_mut()
            .insert((from, to, direction), paths);
    }

    fn windfoil_geometry(&self, c: char, direction: Direction) -> Option<&[WindfoilGeometry]> {
        if direction == Direction::Vertical
            && let Some(geometry) = self
                .vector_vertex_buffer
                .windfoil_geometry(&(c, Direction::Vertical))
        {
            return Some(geometry);
        }
        self.vector_vertex_buffer
            .windfoil_geometry(&(c, Direction::Horizontal))
    }

    pub fn append_chars(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chars: HashSet<char>,
    ) -> Result<(), FontRasterizerError> {
        // 既にバッファに登録済みの char は除外する。
        let chars = chars
            .into_iter()
            .filter(|c| !self.registerd_chars.contains(c))
            .collect::<HashSet<_>>();
        if chars.is_empty() {
            return Ok(());
        }

        debug!("registerd_chars:{:?}", self.registerd_chars);
        debug!("chars:{:?}", chars);

        // char を全て Glyph 情報に変換する
        let chars = chars
            .iter()
            .map(|c| (*c, self.char_width_calculator.get_width(*c)))
            .collect::<Vec<_>>();
        let mut glyphs = self
            .font_vertex_converter
            .convert_chars(&chars)
            .into_iter()
            .filter_map(|result| match result {
                Ok(glyph) => Some(glyph),
                Err(e) => {
                    log::debug!("グリフの登録をスキップ: {e}");
                    None
                }
            })
            .collect::<Vec<_>>();

        while let Some(GlyphVertex {
            c,
            h_layers,
            v_layers,
        }) = glyphs.pop()
        {
            self.vector_vertex_buffer.append_layers(
                device,
                queue,
                (c, Direction::Horizontal),
                h_layers,
            )?;
            if let Some(v_layers) = v_layers {
                self.vector_vertex_buffer.append_layers(
                    device,
                    queue,
                    (c, Direction::Vertical),
                    v_layers,
                )?;
            }
            self.registerd_chars.insert(c);
        }
        Ok(())
    }

    pub fn width(&self, c: char) -> CharWidth {
        self.char_width_calculator.get_width(c)
    }
}

impl CharWidthResolver for GlyphVertexBuffer {
    fn resolve_width(&self, c: char) -> usize {
        match self.width(c) {
            CharWidth::Regular => 1,
            CharWidth::Wide => 2,
            CharWidth::Proportional(width) => (width * 2.0).round().max(0.0) as usize,
        }
    }

    fn resolve_proportional_width(&self, c: char) -> f32 {
        self.width(c).to_f32() * 2.0
    }

    fn layout_mode(&self) -> PhysicalLayoutMode {
        if self.char_width_calculator.is_proportional_font() {
            PhysicalLayoutMode::Proportional
        } else {
            PhysicalLayoutMode::Cell
        }
    }
}
