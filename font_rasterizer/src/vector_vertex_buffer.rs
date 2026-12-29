use std::{collections::BTreeMap, fmt::Debug};

use crate::{color_glyph::GlyphLayer, errors::FontRasterizerError, vector_vertex::VectorVertex};

pub struct VectorVertexBuffer<T> {
    /// 描画順のレイヤーごとの bind group。通常の図形は 1 レイヤーになる。
    buffer_index: BTreeMap<T, Vec<wgpu::BindGroup>>,
}

impl<T> Default for VectorVertexBuffer<T>
where
    T: Ord + Debug,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<T> VectorVertexBuffer<T>
where
    T: Ord + Debug,
{
    pub(crate) fn new() -> Self {
        Self {
            buffer_index: BTreeMap::default(),
        }
    }

    pub fn has_key(&self, key: &T) -> bool {
        self.buffer_index.contains_key(key)
    }

    pub(crate) fn windfoil_draw_info(&self, key: &T) -> Option<&[wgpu::BindGroup]> {
        self.buffer_index.get(key).map(Vec::as_slice)
    }

    pub fn append(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: T,
        glyph_data: VectorVertex,
    ) -> Result<(), FontRasterizerError> {
        let paths = crate::windfoil::upload(device, queue, &glyph_data.curves(), None)?;
        self.buffer_index.insert(key, vec![paths]);
        Ok(())
    }

    /// レイヤーごとに色を持つグリフを登録する。色のないレイヤーはインスタンスの色で塗る。
    pub(crate) fn append_layers(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: T,
        layers: Vec<GlyphLayer>,
    ) -> Result<(), FontRasterizerError> {
        let paths = layers
            .into_iter()
            .map(|layer| {
                crate::windfoil::upload(device, queue, &layer.vertex.curves(), layer.color)
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.buffer_index.insert(key, paths);
        Ok(())
    }
}
