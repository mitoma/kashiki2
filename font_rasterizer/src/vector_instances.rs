use std::{
    collections::BTreeMap,
    fmt::{Debug, Display},
};

use glam::{Mat4, Vec3, Vec4};
use web_time::Duration;

use crate::{
    color_theme::SolarizedColor, morph::MorphTiming, motion::MotionFlags, time::now_millis,
};

#[derive(Clone, Copy, Debug)]
pub struct InstanceAttributes {
    pub position: glam::Vec3,
    pub rotation: glam::Quat,
    // ワールド座標系ごとの拡大率。translation より前に掛かるため位置にも影響する。
    pub world_scale: [f32; 2],
    // 各 glyph 自身の見た目の拡大率。位置は変えたくないが大きさだけ変えたい時はこちらを使う。
    pub instance_scale: [f32; 2],
    pub color: [f32; 3],
    // 不透明度。0.0 で完全に透明、1.0 で不透明。
    pub alpha: f32,
    pub motion: MotionFlags,
    pub start_time: u32,
    pub gain: f32,
    pub duration: Duration,
    /// ベクトル図形間のモーフィングの進行。
    ///
    /// `GlyphInstances::new_morph` または `VectorInstances::new_morph` で作ったインスタンスで使う。
    pub morph: Option<MorphTiming>,
}

#[allow(clippy::too_many_arguments)]
impl InstanceAttributes {
    pub fn new(
        position: glam::Vec3,
        rotation: glam::Quat,
        world_scale: [f32; 2],
        instance_scale: [f32; 2],
        color: [f32; 3],
        motion: MotionFlags,
        start_time: u32,
        gain: f32,
        duration: Duration,
    ) -> Self {
        Self {
            position,
            rotation,
            world_scale,
            instance_scale,
            color,
            alpha: 1.0,
            motion,
            start_time,
            gain,
            duration,
            morph: None,
        }
    }
}

impl Default for InstanceAttributes {
    fn default() -> Self {
        Self {
            position: [10.0, 0.0, 0.0].into(),
            rotation: glam::Quat::IDENTITY,
            world_scale: [1.0, 1.0],
            instance_scale: [1.0, 1.0],
            color: SolarizedColor::Red.get_color(),
            alpha: 1.0,
            motion: MotionFlags::ZERO_MOTION,
            start_time: now_millis(),
            gain: 0.0,
            duration: Duration::ZERO,
            morph: None,
        }
    }
}

impl InstanceAttributes {
    pub fn random_motion(&mut self) {
        self.start_time = now_millis();
        self.duration = Duration::from_millis(1000);
        self.motion = MotionFlags::random_motion();
        self.gain = 1.0;
    }

    fn as_raw(&self) -> InstanceRaw {
        // world_scale * translation * rotation * local_scale と同じ行列を、行列積を使わずに組み立てる。
        // world_scale は translation より前に掛かるので位置にも効く。
        // 位置を保ったまま glyph サイズだけ変えたい場合は instance_scale を使う。
        let mut model = Mat4::from_scale_rotation_translation(
            Vec3::new(self.instance_scale[0], self.instance_scale[1], 1.0),
            self.rotation,
            self.position,
        );
        let world_scale = Vec4::new(self.world_scale[0], self.world_scale[1], 1.0, 1.0);
        model.x_axis *= world_scale;
        model.y_axis *= world_scale;
        model.z_axis *= world_scale;
        model.w_axis *= world_scale;
        InstanceRaw {
            model: model.to_cols_array_2d(),
            color: [self.color[0], self.color[1], self.color[2], self.alpha],
            motion: self.motion.into(),
            start_time: self.start_time,
            gain: self.gain,
            duration: self.duration.as_millis() as u32,
            morph: MorphTiming::as_raw(self.morph.as_ref()),
        }
    }
}

// デフォルトのバッファサイズ
// 一つの char に対して256個単位でインスタンス数を持つことができる。
// 小さい数だと wgpu::Buffer の作り直しの頻度が高くなってコスト大きくなり、
// 大きい数だと余分にメモリを消費するためほどほどのサイズにしている。
// 256 は雰囲気で決めた適当な数。
// ひらがなやアルファベットはもっと大きな数が必要になりそうだが
// 漢字などは 256 でも過剰な場合もありそうなので、バランスが難しいところ。
const DEFAULT_BUFFER_UNIT: u64 = 256;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub enum InstanceKey {
    Monotonic(usize),
    Position(usize, usize),
    // 入力中の文字列を扱うためのキー
    PreeditPosition(usize, usize),
    // 削除アニメーション中でまだ消さないインスタンスのためのキー(退場ごとに一意な ID)
    Retired(usize),
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct InstanceRaw {
    pub(crate) model: [[f32; 4]; 4],
    color: [f32; 4],
    motion: u32,
    start_time: u32,
    gain: f32,
    duration: u32,
    morph: [u32; 3],
}

impl InstanceRaw {
    pub(crate) fn desc<'a>() -> wgpu::VertexBufferLayout<'a> {
        use std::mem;
        wgpu::VertexBufferLayout {
            array_stride: mem::size_of::<InstanceRaw>() as wgpu::BufferAddress,
            // We need to switch from using a step mode of Vertex to Instance
            // This means that our shaders will only change to use the next
            // instance when the shader starts processing a new instance
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    // While our vertex shader only uses locations 0, and 1 now, in later tutorials we'll
                    // be using 2, 3, and 4, for Vertex. We'll start at slot 5 not conflict with them later
                    shader_location: 5,
                    format: wgpu::VertexFormat::Float32x4,
                },
                // A mat4 takes up 4 vertex slots as it is technically 4 vec4s. We need to define a slot
                // for each vec4. We don't have to do this in code though.
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 4]>() as wgpu::BufferAddress,
                    shader_location: 6,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 8]>() as wgpu::BufferAddress,
                    shader_location: 7,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 12]>() as wgpu::BufferAddress,
                    shader_location: 8,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 16]>() as wgpu::BufferAddress,
                    shader_location: 9,
                    format: wgpu::VertexFormat::Float32x4,
                },
                // Action
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 20]>() as wgpu::BufferAddress,
                    shader_location: 10,
                    format: wgpu::VertexFormat::Uint32,
                },
                // Action Started At
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 21]>() as wgpu::BufferAddress,
                    shader_location: 11,
                    format: wgpu::VertexFormat::Uint32,
                },
                // gain
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 22]>() as wgpu::BufferAddress,
                    shader_location: 12,
                    format: wgpu::VertexFormat::Float32,
                },
                // duration
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 23]>() as wgpu::BufferAddress,
                    shader_location: 13,
                    format: wgpu::VertexFormat::Uint32,
                },
                // morph (easing, start_time, duration)
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 24]>() as wgpu::BufferAddress,
                    shader_location: 15,
                    format: wgpu::VertexFormat::Uint32x3,
                },
            ],
        }
    }
}

pub struct VectorInstances<T> {
    pub key: T,
    pub morph_from: Option<T>,
    values: BTreeMap<InstanceKey, InstanceAttributes>,
    device: wgpu::Device,
    buffer_size: u64,
    buffer: wgpu::Buffer,
    updated: bool,
    monotonic_key: usize,
    /// バッファに書き込んだインスタンスに、非線形な変形になりうるモーションが含まれるか
    may_warp: bool,
}

impl<T> VectorInstances<T>
where
    T: Display,
{
    pub fn new(key: T, device: &wgpu::Device) -> Self {
        Self {
            buffer: Self::create_buffer(&key, device, 1),
            key,
            morph_from: None,
            values: BTreeMap::new(),
            device: device.clone(),
            buffer_size: 1,
            updated: false,
            monotonic_key: 0,
            may_warp: false,
        }
    }

    /// `from` の輪郭から `to` の輪郭へモーフィングするインスタンス群を作る。
    pub fn new_morph(from: T, to: T, device: &wgpu::Device) -> Self {
        let mut instances = Self::new(to, device);
        instances.morph_from = Some(from);
        instances
    }

    fn create_buffer(key: &T, device: &wgpu::Device, buffer_size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("Instances Buffer. key:{key}")),
            size: std::mem::size_of::<InstanceRaw>() as u64 * buffer_size * DEFAULT_BUFFER_UNIT,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn first(&self) -> Option<&InstanceAttributes> {
        self.values.values().next()
    }

    pub fn get_mut(&mut self, key: &InstanceKey) -> Option<&mut InstanceAttributes> {
        self.updated = true;
        self.values.get_mut(key)
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn push(&mut self, instance: InstanceAttributes) {
        self.updated = true;
        self.values
            .insert(InstanceKey::Monotonic(self.monotonic_key), instance);
        self.monotonic_key += 1;
    }

    pub fn insert(&mut self, key: InstanceKey, instance: InstanceAttributes) {
        self.updated = true;
        self.values.insert(key, instance);
    }

    pub fn remove(&mut self, key: &InstanceKey) -> Option<InstanceAttributes> {
        if let Some(instance) = self.values.remove(key) {
            self.updated = true;
            Some(instance)
        } else {
            None
        }
    }

    pub fn clear(&mut self) {
        self.updated = true;
        self.values.clear();
        self.monotonic_key = 0;
    }

    /// 全インスタンスのキーを `f` の返す値で付け替える。
    /// 大量のインスタンスを同時に移動する場合に、一件ずつ remove/insert するより高速に処理できる。
    pub fn remap_keys(
        &mut self,
        mut f: impl FnMut(InstanceKey, &mut InstanceAttributes) -> InstanceKey,
    ) {
        self.updated = true;
        let values = std::mem::take(&mut self.values);
        self.values = values
            .into_iter()
            .map(|(key, mut value)| (f(key, &mut value), value))
            .collect();
    }

    pub fn update_buffer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let device_changed = self.device != *device;
        if self.updated || device_changed {
            let mut may_warp = false;
            let value_raws: Vec<InstanceRaw> = self
                .values
                .values()
                .map(|v| {
                    may_warp |= v.motion.may_warp();
                    v.as_raw()
                })
                .collect();
            self.may_warp = may_warp;

            let buffer_size = (self.values.len() as u64 / DEFAULT_BUFFER_UNIT) + 1;
            if device_changed || self.buffer_size < buffer_size {
                self.buffer = Self::create_buffer(&self.key, device, buffer_size);
                self.device = device.clone();
                self.buffer_size = buffer_size;
            }
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(value_raws.as_slice()));

            self.updated = false;
        }
    }

    pub fn to_wgpu_buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// 非線形な変形を変形格子のメッシュで描く必要があるか
    pub fn may_warp(&self) -> bool {
        self.may_warp
    }
}
