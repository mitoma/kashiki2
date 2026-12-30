use std::{fs, rc::Rc};

use crate::{
    buffer_upload::upload_buffer,
    debug_mode::DEBUG_FLAGS,
    glyph_vertex_buffer::{CpuMorphCache, CpuMorphPaths, Direction, GlyphVertexBuffer},
    gpu_timer::{GpuPass, GpuTimer},
    morph::pair_chains_on_cpu,
    overlap_bind_group::OverlapBindGroup,
    rasterizer_pipeline::Buffers,
    screen_bind_group::ScreenBindGroup,
    screen_texture::ScreenTexture,
    screen_vertex_buffer::ScreenVertexBuffer,
    vector_instances::InstanceRaw,
    windfoil,
};

use crate::rasterizer_renderrer::OutlineFillRule;

/// 射影変換で描くグリフの外接四角形の頂点数。windfoil.wgsl の QUAD_VERTICES と一致させる。
const QUAD_VERTICES: u32 = 6;
/// 非線形変形を描く変形格子の分割数。windfoil.wgsl の WARP_GRID と一致させる。
const WARP_GRID: u32 = 12;
const WARP_MESH_VERTICES: u32 = WARP_GRID * WARP_GRID * QUAD_VERTICES;

pub struct RasterizerRenderrer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    enable_antialiasing: bool,
    pub(crate) overlap_bind_group: OverlapBindGroup,
    path_pipeline: wgpu::RenderPipeline,
    morph_pipeline: wgpu::RenderPipeline,
    opaque_opacity_buffer: wgpu::Buffer,
    color_texture: ScreenTexture,
    resolve_bind_group: wgpu::BindGroup,
    resolve_pipeline: wgpu::RenderPipeline,
    resolve_vertices: ScreenVertexBuffer,
}

impl RasterizerRenderrer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        target_texture_format: wgpu::TextureFormat,
        enable_antialiasing: bool,
        outline_fill_rule: OutlineFillRule,
    ) -> Self {
        let path_shader = if DEBUG_FLAGS.debug_shader {
            fs::read_to_string("font_rasterizer/src/shader/windfoil.wgsl").unwrap()
        } else {
            include_str!("shader/windfoil.wgsl").to_owned()
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Windfoil"),
            source: wgpu::ShaderSource::Wgsl(path_shader.as_str().into()),
        });
        let overlap_bind_group = OverlapBindGroup::new(device, queue, width, height);
        let paths_layout = windfoil::layout(device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Windfoil pipeline layout"),
            bind_group_layouts: &[Some(&overlap_bind_group.layout), Some(&paths_layout)],
            immediate_size: 0,
        });
        // モーフィングは変形前のグリフを group 1、変形後を group 2 に置く。
        let morph_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Windfoil morph pipeline layout"),
                bind_group_layouts: &[
                    Some(&overlap_bind_group.layout),
                    Some(&paths_layout),
                    Some(&paths_layout),
                ],
                immediate_size: 0,
            });
        let color_texture = ScreenTexture::new_with_format(
            device,
            (width, height),
            wgpu::TextureFormat::Rgba16Float,
            Some("Windfoil premultiplied color"),
        );
        let path_pipeline = Self::create_path_pipeline(
            device,
            &shader,
            &pipeline_layout,
            "Windfoil paths",
            "vs_windfoil",
            match outline_fill_rule {
                OutlineFillRule::EvenOdd => "fs_windfoil_even_odd",
                OutlineFillRule::NonZero => "fs_windfoil_non_zero",
            },
            color_texture.texture_format,
        );
        let morph_pipeline = Self::create_path_pipeline(
            device,
            &shader,
            &morph_pipeline_layout,
            "Windfoil morph paths",
            "vs_windfoil_morph",
            match outline_fill_rule {
                OutlineFillRule::EvenOdd => "fs_windfoil_morph_even_odd",
                OutlineFillRule::NonZero => "fs_windfoil_morph_non_zero",
            },
            color_texture.texture_format,
        );

        let resolve_layout = ScreenBindGroup::new(device);
        let resolve_bind_group = resolve_layout.to_bind_group(device, &color_texture);
        let resolve_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Windfoil straight-alpha resolve"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}",
                    include_str!("shader/screen_shader.wgsl"),
                    "@fragment fn fs_resolve(input: VertexOutput) -> @location(0) vec4<f32> {\n\
                 let color = textureSample(t_diffuse, s_diffuse, input.tex_coords);\n\
                 return vec4<f32>(color.rgb / max(color.a, 1e-8), color.a);\n}"
                )
                .into(),
            ),
        });
        let resolve_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Windfoil resolve layout"),
                bind_group_layouts: &[Some(&resolve_layout.layout)],
                immediate_size: 0,
            });
        let resolve_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Windfoil resolve"),
            layout: Some(&resolve_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &resolve_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(ScreenVertexBuffer::desc())],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &resolve_shader,
                entry_point: Some("fs_resolve"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_texture_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let opaque_opacity_buffer = upload_buffer(
            device,
            queue,
            "Windfoil opaque batch",
            bytemuck::bytes_of(&1.0_f32),
            wgpu::BufferUsages::VERTEX,
        );
        Self {
            device: device.clone(),
            queue: queue.clone(),
            enable_antialiasing,
            overlap_bind_group,
            path_pipeline,
            morph_pipeline,
            opaque_opacity_buffer,
            color_texture,
            resolve_bind_group,
            resolve_pipeline,
            resolve_vertices: ScreenVertexBuffer::new_buffer(device, queue),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn create_path_pipeline(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        layout: &wgpu::PipelineLayout,
        label: &str,
        vertex_entry_point: &str,
        fragment_entry_point: &str,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(vertex_entry_point),
                buffers: &[
                    Some(InstanceRaw::desc()),
                    // stride 0 でバッチ内の全インスタンスに同じ不透明度を使う。
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 0,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &[wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 14,
                            format: wgpu::VertexFormat::Float32,
                        }],
                    }),
                ],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fragment_entry_point),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
    }

    pub fn prepare(
        &mut self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        view_proj: ([[f32; 4]; 4], [[f32; 4]; 4]),
    ) {
        self.overlap_bind_group
            .update(view_proj, self.enable_antialiasing as u32);
        self.overlap_bind_group.update_buffer(queue);
    }

    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        buffers: Buffers,
        target_view: &wgpu::TextureView,
    ) {
        self.render_many(encoder, &[buffers], target_view, None);
    }

    pub(crate) fn render_many(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        buffers: &[Buffers],
        target_view: &wgpu::TextureView,
        gpu_timer: Option<&GpuTimer>,
    ) {
        let mut draws = Vec::new();
        for (batch_index, buffers) in buffers.iter().enumerate() {
            if let Some((vertices, instances)) = buffers.vector_buffers {
                for instance in instances {
                    if let Some(paths) = vertices.windfoil_draw_info(&instance.key) {
                        draws.push(Draw {
                            paths: DrawPaths::Layers(paths),
                            source: instance.to_wgpu_buffer(),
                            count: instance.len() as u32,
                            may_warp: instance.may_warp(),
                            batch_index,
                        });
                    }
                }
            }

            if let Some((vertices, instances)) = buffers.glyph_buffers {
                for instance in instances {
                    let Some(paths) = vertices.windfoil_draw_info(&instance.c, &instance.direction)
                    else {
                        continue;
                    };
                    let morph_from = instance
                        .morph_from
                        .and_then(|from| vertices.windfoil_draw_info(&from, &instance.direction));
                    let paired = instance
                        .morph_from
                        .filter(|_| instance.pairs_on_cpu())
                        .and_then(|from| {
                            self.cpu_morph_draw_info(vertices, from, instance.c, instance.direction)
                        });
                    // モーフィングは単色のグリフ同士だけ。それ以外は変形後のグリフをそのまま描く。
                    let paths = match (paired, morph_from, paths) {
                        (Some(paths), _, _) => DrawPaths::CpuMorph(paths),
                        (_, Some([from]), [to]) => DrawPaths::Morph { from, to },
                        (_, _, _) => DrawPaths::Layers(paths),
                    };
                    draws.push(Draw {
                        paths,
                        source: instance.to_wgpu_buffer(),
                        count: instance.len() as u32,
                        may_warp: instance.may_warp(),
                        batch_index,
                    });
                }
            }
        }
        let opacity_buffer = buffers.iter().any(|batch| batch.opacity != 1.0).then(|| {
            let opacities: Vec<f32> = buffers.iter().map(|batch| batch.opacity).collect();
            upload_buffer(
                &self.device,
                &self.queue,
                "Windfoil batch opacity",
                bytemuck::cast_slice(&opacities),
                wgpu::BufferUsages::VERTEX,
            )
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Windfoil paths"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_texture.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: gpu_timer.map(|timer| timer.pass_writes(GpuPass::WindfoilPaths)),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.overlap_bind_group.bind_group, &[]);
            if opacity_buffer.is_none() {
                pass.set_vertex_buffer(1, self.opaque_opacity_buffer.slice(..));
            }
            let mut last_batch_index = None;
            let mut morphing = None;
            for draw in &draws {
                let count = draw.count;
                pass.set_vertex_buffer(0, draw.source.slice(..));
                if let Some(buffer) = &opacity_buffer
                    && last_batch_index != Some(draw.batch_index)
                {
                    let size = std::mem::size_of::<f32>() as u64;
                    let offset = draw.batch_index as u64 * size;
                    pass.set_vertex_buffer(1, buffer.slice(offset..offset + size));
                    last_batch_index = Some(draw.batch_index);
                }
                let is_morph =
                    matches!(draw.paths, DrawPaths::Morph { .. } | DrawPaths::CpuMorph(_));
                if morphing != Some(is_morph) {
                    pass.set_pipeline(if is_morph {
                        &self.morph_pipeline
                    } else {
                        &self.path_pipeline
                    });
                    morphing = Some(is_morph);
                }
                let draw_paths = |pass: &mut wgpu::RenderPass| {
                    pass.draw(0..QUAD_VERTICES, 0..count);
                    if draw.may_warp {
                        pass.draw(QUAD_VERTICES..QUAD_VERTICES + WARP_MESH_VERTICES, 0..count);
                    }
                };
                match draw.paths {
                    // カラーグリフはレイヤーを描画順に重ねる。インスタンスは全レイヤーで共通。
                    DrawPaths::Layers(layers) => {
                        for paths in layers {
                            pass.set_bind_group(1, paths, &[]);
                            draw_paths(&mut pass);
                        }
                    }
                    DrawPaths::Morph { from, to } => {
                        pass.set_bind_group(1, from, &[]);
                        pass.set_bind_group(2, to, &[]);
                        draw_paths(&mut pass);
                    }
                    DrawPaths::CpuMorph(ref paths) => {
                        pass.set_bind_group(1, &paths.from, &[]);
                        pass.set_bind_group(2, &paths.to, &[]);
                        draw_paths(&mut pass);
                    }
                }
            }
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Windfoil straight-alpha resolve"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: gpu_timer.map(|timer| timer.pass_writes(GpuPass::WindfoilResolve)),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.resolve_pipeline);
        pass.set_bind_group(0, &self.resolve_bind_group, &[]);
        pass.set_vertex_buffer(0, self.resolve_vertices.vertex_buffer.slice(..));
        pass.set_index_buffer(
            self.resolve_vertices.index_buffer.slice(..),
            wgpu::IndexFormat::Uint16,
        );
        pass.draw_indexed(self.resolve_vertices.index_range.clone(), 0, 0..1);
    }

    fn cpu_morph_draw_info(
        &self,
        vertices: &GlyphVertexBuffer,
        from: char,
        to: char,
        direction: Direction,
    ) -> Option<Rc<CpuMorphPaths>> {
        let key = (from, to);
        if let Some(cached) = vertices.cached_cpu_morph_paths(from, to, direction) {
            return match cached {
                CpuMorphCache::Ready(paths) => Some(paths),
                CpuMorphCache::Failed => None,
            };
        }

        let (from, to) = vertices.windfoil_morph_geometry(from, to, direction)?;
        let (from, to) = pair_chains_on_cpu(from, to);
        let paths: Result<Rc<CpuMorphPaths>, crate::errors::FontRasterizerError> = (|| {
            let from = windfoil::upload_prechained(&self.device, &self.queue, &from, None)?;
            let to = windfoil::upload_prechained(&self.device, &self.queue, &to, None)?;
            Ok(Rc::new(CpuMorphPaths { from, to }))
        })();
        match paths {
            Ok(paths) => {
                vertices.cache_cpu_morph_paths(
                    key.0,
                    key.1,
                    direction,
                    CpuMorphCache::Ready(Rc::clone(&paths)),
                );
                Some(paths)
            }
            Err(error) => {
                log::error!("CPU モーフィング用の輪郭を登録できません: {error}");
                vertices.cache_cpu_morph_paths(key.0, key.1, direction, CpuMorphCache::Failed);
                None
            }
        }
    }
}

enum DrawPaths<'a> {
    /// 描画順に重ねるレイヤーの bind group
    Layers(&'a [wgpu::BindGroup]),
    /// 変形前と変形後のグリフの間をモーフィングする
    Morph {
        from: &'a wgpu::BindGroup,
        to: &'a wgpu::BindGroup,
    },
    /// CPU で 1:1 対応した変形前と変形後のグリフ
    CpuMorph(Rc<CpuMorphPaths>),
}

struct Draw<'a> {
    paths: DrawPaths<'a>,
    source: &'a wgpu::Buffer,
    count: u32,
    may_warp: bool,
    batch_index: usize,
}
