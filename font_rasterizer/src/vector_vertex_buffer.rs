use std::{collections::BTreeMap, fmt::Debug};

use crate::{
    color_glyph::GlyphLayer,
    errors::FontRasterizerError,
    vector_vertex::{QuadraticCurve, VectorVertex},
};

pub(crate) struct WindfoilGeometry {
    pub(crate) curves: Vec<QuadraticCurve>,
    pub(crate) layer_color: Option<[f32; 4]>,
}

struct WindfoilPaths {
    bind_groups: Vec<wgpu::BindGroup>,
    geometries: Vec<WindfoilGeometry>,
}

pub struct VectorVertexBuffer<T> {
    /// 描画順のレイヤーごとの bind group。通常の図形は 1 レイヤーになる。
    buffer_index: BTreeMap<T, WindfoilPaths>,
    retain_geometry: bool,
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
            retain_geometry: false,
        }
    }

    pub(crate) fn new_with_geometry() -> Self {
        Self {
            retain_geometry: true,
            ..Self::new()
        }
    }

    pub fn has_key(&self, key: &T) -> bool {
        self.buffer_index.contains_key(key)
    }

    pub(crate) fn windfoil_draw_info(&self, key: &T) -> Option<&[wgpu::BindGroup]> {
        self.buffer_index
            .get(key)
            .map(|paths| paths.bind_groups.as_slice())
    }

    pub(crate) fn windfoil_geometry(&self, key: &T) -> Option<&[WindfoilGeometry]> {
        self.buffer_index
            .get(key)
            .map(|paths| paths.geometries.as_slice())
    }

    pub fn append(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: T,
        glyph_data: VectorVertex,
    ) -> Result<(), FontRasterizerError> {
        let curves = glyph_data.curves();
        let paths = crate::windfoil::upload(device, queue, &curves, None)?;
        self.buffer_index.insert(
            key,
            WindfoilPaths {
                bind_groups: vec![paths],
                geometries: if self.retain_geometry {
                    vec![WindfoilGeometry {
                        curves,
                        layer_color: None,
                    }]
                } else {
                    Vec::new()
                },
            },
        );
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
        let mut paths = Vec::with_capacity(layers.len());
        let mut geometries = Vec::with_capacity(layers.len());
        for layer in layers {
            let curves = layer.vertex.curves();
            paths.push(crate::windfoil::upload(
                device,
                queue,
                &curves,
                layer.color,
            )?);
            if self.retain_geometry {
                geometries.push(WindfoilGeometry {
                    curves,
                    layer_color: layer.color,
                });
            }
        }
        self.buffer_index.insert(
            key,
            WindfoilPaths {
                bind_groups: paths,
                geometries,
            },
        );
        Ok(())
    }
}
