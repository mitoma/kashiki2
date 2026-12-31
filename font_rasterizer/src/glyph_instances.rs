use crate::{
    glyph_vertex_buffer::Direction,
    vector_instances::{InstanceAttributes, InstanceKey, VectorInstances},
};

pub struct GlyphInstances {
    pub c: char,
    pub direction: Direction,
    /// Some ならこの文字から `c` へモーフィングするインスタンス群。
    pub morph_from: Option<char>,
    instances: VectorInstances<char>,
}

impl GlyphInstances {
    pub fn new(c: char, device: &wgpu::Device) -> Self {
        Self {
            c,
            direction: Direction::Horizontal,
            morph_from: None,
            instances: VectorInstances::new(c, device),
        }
    }

    /// `from` の輪郭から `to` の輪郭へ変形しながら描くインスタンス群を作る。
    /// 進行は各インスタンスの [`InstanceAttributes::morph`] で指定する。
    ///
    /// 両方の文字を `GlyphVertexBuffer::append_chars` で登録しておく必要がある。
    /// カラーグリフは描画順のレイヤーごとに輪郭と色をモーフィングする。
    /// レイヤー数が異なる場合、余ったレイヤーは空の輪郭から出現または空の輪郭へ消滅する。
    /// モーフィングはバンドによる高速化が効かず通常より重いため、
    /// 変形が終わったインスタンスは通常の `GlyphInstances` へ移すこと。
    pub fn new_morph(from: char, to: char, device: &wgpu::Device) -> Self {
        Self {
            morph_from: Some(from),
            ..Self::new(to, device)
        }
    }

    pub fn set_direction(&mut self, direction: &Direction) {
        self.direction = *direction;
    }

    pub fn len(&self) -> usize {
        self.instances.len()
    }

    pub fn first(&self) -> Option<&InstanceAttributes> {
        self.instances.first()
    }

    pub fn get_mut(&mut self, key: &InstanceKey) -> Option<&mut InstanceAttributes> {
        self.instances.get_mut(key)
    }

    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    pub fn push(&mut self, instance: InstanceAttributes) {
        self.instances.push(instance);
    }

    pub fn insert(&mut self, key: InstanceKey, instance: InstanceAttributes) {
        self.instances.insert(key, instance);
    }

    pub fn remove(&mut self, key: &InstanceKey) -> Option<InstanceAttributes> {
        self.instances.remove(key)
    }

    pub fn clear(&mut self) {
        self.instances.clear();
    }

    pub fn remap_keys(
        &mut self,
        f: impl FnMut(InstanceKey, &mut InstanceAttributes) -> InstanceKey,
    ) {
        self.instances.remap_keys(f);
    }

    pub fn update_buffer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.instances.update_buffer(device, queue);
    }

    pub fn to_wgpu_buffer(&self) -> &wgpu::Buffer {
        self.instances.to_wgpu_buffer()
    }

    pub fn may_warp(&self) -> bool {
        self.instances.may_warp()
    }
}
