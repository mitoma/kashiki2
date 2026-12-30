use crate::{
    glyph_vertex_buffer::Direction,
    vector_instances::{InstanceAttributes, InstanceKey, VectorInstances},
};

pub struct GlyphInstances {
    pub c: char,
    pub direction: Direction,
    /// Some ならこの文字から `c` へモーフィングするインスタンス群。
    pub morph_from: Option<char>,
    pair_on_cpu: bool,
    instances: VectorInstances<char>,
}

impl GlyphInstances {
    pub fn new(c: char, device: &wgpu::Device) -> Self {
        Self {
            c,
            direction: Direction::Horizontal,
            morph_from: None,
            pair_on_cpu: false,
            instances: VectorInstances::new(c, device),
        }
    }

    /// `from` の輪郭から `to` の輪郭へ変形しながら描くインスタンス群を作る。
    /// 進行は各インスタンスの [`InstanceAttributes::morph`] で指定する。
    ///
    /// 両方の文字を `GlyphVertexBuffer::append_chars` で登録しておく必要がある。
    /// どちらかがカラーグリフ (複数レイヤー) の場合はモーフィングせずに `to` を描く。
    /// モーフィングはバンドによる高速化が効かず通常より重いため、
    /// 変形が終わったインスタンスは通常の `GlyphInstances` へ移すこと。
    pub fn new_morph(from: char, to: char, device: &wgpu::Device) -> Self {
        Self {
            morph_from: Some(from),
            ..Self::new(to, device)
        }
    }

    /// CPU で 2 つの輪郭を弧長に沿って 1:1 対応させてから描くインスタンス群を作る。
    ///
    /// 対応済みの連鎖は最初の描画時に GPU へ upload され、ペア単位でキャッシュされる。
    /// `MorphTiming::pairing` は GPU の未対応付けモード向けで、CPU 対応では曲線数が同じため
    /// 影響しない。
    pub fn new_morph_cpu(from: char, to: char, device: &wgpu::Device) -> Self {
        Self {
            pair_on_cpu: true,
            ..Self::new_morph(from, to, device)
        }
    }

    pub(crate) fn pairs_on_cpu(&self) -> bool {
        self.pair_on_cpu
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
