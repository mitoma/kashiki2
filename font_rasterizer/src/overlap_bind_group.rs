use crate::{buffer_upload::upload_buffer, time::now_millis};

/// 画面上の円の内側を虫眼鏡のように拡大するレンズ効果。
/// Windfoil がピクセルごとにレンズを通した位置のアウトラインを評価するので、拡大しても輪郭はぼやけない。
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
#[derive(Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    view_proj: [[f32; 4]; 4],
    default_view_proj: [[f32; 4]; 4],
    time: u32,
    width: u32,
    enable_antialiasing: u32,
    height: u32,
    lens_center: [f32; 2],
    lens_viewport: [f32; 2],
    /// 0 以下ならレンズなし
    lens_radius: f32,
    /// strength を反映した中心での拡大率
    lens_magnification: f32,
    _lens_padding: [f32; 2],
}

/// オーバーラップ用の BindGroup。
/// Uniforms として現在時刻のみ渡している。
pub struct OverlapBindGroup {
    uniforms: Uniforms,
    buffer: wgpu::Buffer,
    pub(crate) bind_group: wgpu::BindGroup,
    pub(crate) layout: wgpu::BindGroupLayout,
}

impl Default for Uniforms {
    fn default() -> Self {
        Self {
            view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            default_view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            time: now_millis(),
            width: 0,
            enable_antialiasing: 1,
            height: 0,
            lens_center: [0.0; 2],
            lens_viewport: [1.0; 2],
            lens_radius: 0.0,
            lens_magnification: 1.0,
            _lens_padding: [0.0; 2],
        }
    }
}

impl OverlapBindGroup {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            entries: &[
                // Uniforms
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
            label: Some("Overlap Bind Group Layout"),
        });

        let uniforms = Uniforms {
            width,
            height,
            ..Default::default()
        };
        let buffer = upload_buffer(
            device,
            queue,
            "Uniform Buffer",
            bytemuck::bytes_of(&uniforms),
            wgpu::BufferUsages::UNIFORM,
        );
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
            label: Some("Overlap Bind Group"),
        });

        Self {
            uniforms,
            buffer,
            bind_group,
            layout,
        }
    }

    pub fn update(&mut self, view_proj: ([[f32; 4]; 4], [[f32; 4]; 4]), enable_antialiasing: u32) {
        self.uniforms.view_proj = view_proj.0;
        self.uniforms.default_view_proj = view_proj.1;
        self.uniforms.time = now_millis();
        self.uniforms.enable_antialiasing = enable_antialiasing;
    }

    pub fn set_lens(&mut self, lens: Option<ScreenLens>) {
        let lens = lens.filter(|lens| {
            lens.radius > 0.0
                && lens.strength > 0.0
                && lens.magnification > 1.0
                && lens.viewport.iter().all(|size| *size > 0.0)
        });
        let Some(lens) = lens else {
            self.uniforms.lens_radius = 0.0;
            self.uniforms.lens_magnification = 1.0;
            return;
        };
        let strength = lens.strength.min(1.0);
        self.uniforms.lens_center = lens.center;
        self.uniforms.lens_viewport = lens.viewport;
        self.uniforms.lens_radius = lens.radius;
        self.uniforms.lens_magnification = 1.0 + (lens.magnification - 1.0) * strength;
    }

    pub fn update_buffer(&mut self, queue: &wgpu::Queue) {
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&[self.uniforms]))
    }
}
