use std::{collections::BTreeMap, fmt::Debug};

use crate::{errors::FontRasterizerError, vector_vertex::VectorVertex};

pub struct VectorVertexBuffer<T> {
    buffer_index: BTreeMap<T, wgpu::BindGroup>,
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

    pub(crate) fn windfoil_draw_info(&self, key: &T) -> Option<&wgpu::BindGroup> {
        self.buffer_index.get(key)
    }

    pub fn append(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: T,
        glyph_data: VectorVertex,
    ) -> Result<(), FontRasterizerError> {
        let paths = crate::windfoil::upload(device, queue, &glyph_data.curves())?;
        self.buffer_index.insert(key, paths);
        Ok(())
    }
}
