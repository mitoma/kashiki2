use bytemuck::{Pod, Zeroable};

use crate::screen_texture::ScreenTexture;

/// 文字レイヤーを画面へ合成するときに掛けるレンズ（虫眼鏡）効果。
///
/// 座標はウィンドウ左上を原点とする物理ピクセル。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenLens {
    pub center: [f32; 2],
    pub radius: f32,
    /// レンズ中心での拡大率（1.0 で等倍）
    pub magnification: f32,
    /// 0.0（効果なし）〜 1.0（最大）。フェードイン・アウトに使う
    pub strength: f32,
    /// center と radius の基準となるウィンドウサイズ
    pub viewport: [f32; 2],
}

#[repr(C)]
#[derive(Copy, Clone, Default, Pod, Zeroable)]
struct ScreenLensUniforms {
    center: [f32; 2],
    viewport: [f32; 2],
    radius: f32,
    magnification: f32,
    strength: f32,
    _padding: f32,
}

impl From<Option<ScreenLens>> for ScreenLensUniforms {
    fn from(lens: Option<ScreenLens>) -> Self {
        let Some(lens) = lens else {
            return Self::default();
        };
        Self {
            center: lens.center,
            viewport: lens.viewport,
            radius: lens.radius,
            magnification: lens.magnification,
            strength: lens.strength,
            _padding: 0.0,
        }
    }
}

/// Screen用の BindGroup。
/// Outline の Texture をアンチエイリアスする
pub struct ScreenBindGroup {
    pub(crate) layout: wgpu::BindGroupLayout,
    lens_buffer: wgpu::Buffer,
}

impl ScreenBindGroup {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
            label: Some("Outline Bind Group Layout"),
        });
        let lens_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Screen Lens Uniform Buffer"),
            size: std::mem::size_of::<ScreenLensUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            layout,
            lens_buffer,
        }
    }

    pub(crate) fn update_lens(&self, queue: &wgpu::Queue, lens: Option<ScreenLens>) {
        let uniforms = ScreenLensUniforms::from(lens);
        queue.write_buffer(&self.lens_buffer, 0, bytemuck::bytes_of(&uniforms));
    }

    pub fn to_bind_group(
        &self,
        device: &wgpu::Device,
        overlap_texture: &ScreenTexture,
    ) -> wgpu::BindGroup {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&overlap_texture.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.lens_buffer.as_entire_binding(),
                },
            ],
            label: Some("Outline Bind Group"),
        })
    }
}
