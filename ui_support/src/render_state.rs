use std::sync::{Arc, mpsc::Receiver};

use font_collector::FontRepository;
use font_rasterizer::{
    char_width_calcurator::CharWidthCalculator,
    color_theme::ColorTheme,
    context::{StateContext, WindowSize},
    glyph_vertex_buffer::{Direction, GlyphVertexBuffer},
    gpu_timer::{GpuPassTimes, GpuTimer},
    rasterizer_pipeline::{Buffers, Quarity, RasterizerPipeline},
    svg::SvgVertexBuffer,
    vector_vertex_buffer::VectorVertexBuffer,
};

use crate::ui_context::{Senders, UiContext};
use image::{DynamicImage, ImageBuffer, Rgba};
use log::{error, info, warn};

use crate::{
    InputResult, RenderData, SimpleStateCallback, easing_value::EasingPointN,
    layout_engine::ImeCursorAnchor, metrics_counter::record_start_of_phase,
};

use stroke_parser::Action;
use wgpu::{CurrentSurfaceTexture, InstanceDescriptor, SubmissionIndex};
use winit::{
    dpi::PhysicalSize,
    event::WindowEvent,
    window::{ImeRequestData, Window},
};

fn model_batches_to_buffers<'a>(
    glyph_vertex_buffer: &'a GlyphVertexBuffer,
    vector_vertex_buffer: &'a VectorVertexBuffer<String>,
    batches: &'a [crate::layout_engine::ModelRenderBatch<'a>],
) -> Vec<Buffers<'a>> {
    let mut buffers = Vec::new();
    for batch in batches {
        if !batch.surface_instances.is_empty() {
            buffers.push(Buffers {
                glyph_buffers: None,
                vector_buffers: Some((vector_vertex_buffer, &batch.surface_instances)),
                opacity: batch.opacity,
            });
        }

        let glyph_buffers = (!batch.glyph_instances.is_empty())
            .then_some((glyph_vertex_buffer, &batch.glyph_instances[..]));
        let vector_buffers = (!batch.vector_instances.is_empty())
            .then_some((vector_vertex_buffer, &batch.vector_instances[..]));
        if glyph_buffers.is_some() || vector_buffers.is_some() {
            buffers.push(Buffers {
                glyph_buffers,
                vector_buffers,
                opacity: batch.opacity,
            });
        }
    }
    buffers
}

// レンダリング対象を表す。
pub(crate) enum RenderTargetRequest {
    Window { window: Arc<Box<dyn Window>> },
    Image { window_size: WindowSize },
}

impl RenderTargetRequest {
    fn window_size(&self) -> WindowSize {
        match self {
            RenderTargetRequest::Window { window } => {
                let PhysicalSize { width, height } = window.surface_size();
                WindowSize::new(width, height)
            }
            RenderTargetRequest::Image { window_size } => *window_size,
        }
    }
}

// レンダリング結果を返す。
// ウィンドウの場合は画面に表示されるので値は無いが、イメージの場合はイメージバッファを返す。
pub enum RenderTargetResponse {
    Window,
    Image(ImageBuffer<Rgba<u8>, Vec<u8>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceAcquireError {
    Timeout,
    Occluded,
    Outdated,
    Lost,
    Validation,
}

enum RenderTarget {
    Window {
        surface: wgpu::Surface<'static>,
        surface_texture: Option<wgpu::SurfaceTexture>,
        config: wgpu::SurfaceConfiguration,
        needs_reconfigure_after_present: bool,
    },
    Image {
        surface_texture: wgpu::Texture,
        output_buffer: wgpu::Buffer,
    },
}

impl RenderTarget {
    /// wgpu の COPY_BYTES_PER_ROW_ALIGNMENT (256バイト) 要件を満たすように
    /// パディングを追加した bytes_per_row を計算する。
    fn padded_bytes_per_row(width: u32, format: wgpu::TextureFormat) -> u32 {
        let bytes_per_pixel = format.block_copy_size(None).unwrap();
        let unpadded_bytes_per_row = bytes_per_pixel * width;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        (unpadded_bytes_per_row + align - 1).div_ceil(align) * align
    }

    fn format(&self) -> wgpu::TextureFormat {
        match self {
            RenderTarget::Window { config, .. } => config.format,
            RenderTarget::Image {
                surface_texture, ..
            } => surface_texture.format(),
        }
    }

    fn get_screen_view(&mut self) -> Result<wgpu::TextureView, SurfaceAcquireError> {
        match self {
            RenderTarget::Window {
                surface,
                surface_texture,
                needs_reconfigure_after_present,
                ..
            } => {
                let st = match surface.get_current_texture() {
                    CurrentSurfaceTexture::Success(st) => st,
                    CurrentSurfaceTexture::Suboptimal(st) => {
                        *needs_reconfigure_after_present = true;
                        st
                    }
                    CurrentSurfaceTexture::Timeout => return Err(SurfaceAcquireError::Timeout),
                    CurrentSurfaceTexture::Occluded => return Err(SurfaceAcquireError::Occluded),
                    CurrentSurfaceTexture::Outdated => return Err(SurfaceAcquireError::Outdated),
                    CurrentSurfaceTexture::Lost => return Err(SurfaceAcquireError::Lost),
                    CurrentSurfaceTexture::Validation => {
                        return Err(SurfaceAcquireError::Validation);
                    }
                };
                let texture_view = st
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                surface_texture.replace(st);
                Ok(texture_view)
            }
            RenderTarget::Image {
                surface_texture, ..
            } => Ok(surface_texture.create_view(&wgpu::TextureViewDescriptor::default())),
        }
    }

    fn pre_submit(&mut self, encoder: &mut wgpu::CommandEncoder, context: &UiContext) {
        match &self {
            RenderTarget::Window { .. } => {
                // 何もしない
            }
            RenderTarget::Image {
                surface_texture,
                output_buffer,
            } => {
                let size = context.window_size();
                let padded_bytes_per_row =
                    Self::padded_bytes_per_row(size.width, surface_texture.format());
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        aspect: wgpu::TextureAspect::All,
                        texture: surface_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: output_buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(padded_bytes_per_row),
                            rows_per_image: Some(size.height),
                        },
                    },
                    wgpu::Extent3d {
                        width: size.width,
                        height: size.height,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
    }

    async fn flush(
        &mut self,
        context: &UiContext,
        submission_index: SubmissionIndex,
    ) -> RenderTargetResponse {
        match self {
            RenderTarget::Window {
                surface,
                surface_texture,
                config,
                needs_reconfigure_after_present,
            } => {
                context.queue().present(surface_texture.take().unwrap());
                if *needs_reconfigure_after_present {
                    surface.configure(context.device(), config);
                    *needs_reconfigure_after_present = false;
                }
                RenderTargetResponse::Window
            }
            RenderTarget::Image {
                surface_texture,
                output_buffer,
            } => {
                let size = context.window_size();
                let format = surface_texture.format();
                let bytes_per_pixel = format.block_copy_size(None).unwrap();
                let padded_bytes_per_row = Self::padded_bytes_per_row(size.width, format);
                let unpadded_bytes_per_row = bytes_per_pixel * size.width;
                let buffer = {
                    let buffer_slice = output_buffer.slice(..);
                    let (tx, rx) = futures::channel::oneshot::channel();
                    buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
                        tx.send(result).unwrap();
                    });
                    loop {
                        let result = context
                            .device()
                            .poll(wgpu::wgt::PollType::Wait {
                                submission_index: Some(submission_index.clone()),
                                timeout: Some(std::time::Duration::from_secs(5)),
                            })
                            .unwrap();
                        match result {
                            wgpu::PollStatus::QueueEmpty => break,
                            wgpu::PollStatus::WaitSucceeded => break,
                            wgpu::PollStatus::Poll => log::warn!("polling..."),
                        }
                    }
                    rx.await.unwrap().unwrap();

                    let buffer_slice = output_buffer.slice(..);
                    let data = buffer_slice.get_mapped_range().unwrap();

                    // パディングを除去して実際の画像データのみを抽出
                    let raw_data = if padded_bytes_per_row == unpadded_bytes_per_row {
                        // パディングがない場合は直接コピー（最適化）
                        data.to_vec()
                    } else {
                        // パディングがある場合は行ごとに必要なバイトのみを抽出
                        let mut result =
                            Vec::with_capacity((unpadded_bytes_per_row * size.height) as usize);
                        for row in 0..size.height {
                            let offset = (row * padded_bytes_per_row) as usize;
                            result.extend_from_slice(
                                &data[offset..offset + unpadded_bytes_per_row as usize],
                            );
                        }
                        result
                    };

                    ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(size.width, size.height, raw_data)
                        .unwrap()
                };
                output_buffer.unmap();
                RenderTargetResponse::Image(buffer)
            }
        }
    }
}

pub(crate) struct RenderState {
    pub(crate) context: UiContext,

    quarity: Quarity,

    render_target: RenderTarget,

    rasterizer_pipeline: RasterizerPipeline,
    /// ヘッドレス実行で TIMESTAMP_QUERY が使えるときだけ Some
    gpu_timer: Option<GpuTimer>,
    glyph_vertex_buffer: GlyphVertexBuffer,
    svg_vertex_buffer: SvgVertexBuffer,

    simple_state_callback: Box<dyn SimpleStateCallback>,
    ime_cursor_anchor: ImeCursorAnchor,

    background_color: EasingPointN<4>,
    background_image: Option<DynamicImage>,
    shader_art: Option<String>,

    pub(crate) ui_string_receiver: Receiver<String>,
    pub(crate) ui_svg_receiver: Receiver<(String, String)>,
    pub(crate) action_queue_receiver: Receiver<Action>,
    pub(crate) post_action_queue_receiver: Receiver<Action>,
}

impl RenderState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn new(
        render_target_request: RenderTargetRequest,
        quarity: Quarity,
        color_theme: ColorTheme,
        mut simple_state_callback: Box<dyn SimpleStateCallback>,
        font_repository: FontRepository,
        performance_mode: bool,
        transparent_background: bool,
        background_image: Option<DynamicImage>,
        shader_art: Option<String>,
    ) -> Self {
        let editor_settings = simple_state_callback.initial_editor_settings();
        let window_size = render_target_request.window_size();

        // The instance is a handle to our GPU
        // BackendBit::PRIMARY => Vulkan + Metal + DX12 + Browser WebGPU
        let mut instance_descriptor = InstanceDescriptor::new_without_display_handle_from_env();
        // サーフェスなし(ウィンドウなし)描画は Windows の Vulkan ドライバで描画コマンドが
        // ラスタライズされない既知の不具合があるため、Image (headless) 用途では DX12 を強制する。
        if cfg!(target_os = "windows")
            && matches!(render_target_request, RenderTargetRequest::Image { .. })
        {
            instance_descriptor.backends = wgpu::Backends::DX12;
        }
        let instance = wgpu::Instance::new(instance_descriptor);

        let surface = match &render_target_request {
            RenderTargetRequest::Window { window } => {
                Some(instance.create_surface(window.clone()).unwrap())
            }
            RenderTargetRequest::Image { .. } => None,
        };

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: if performance_mode {
                    wgpu::PowerPreference::HighPerformance
                } else {
                    wgpu::PowerPreference::default()
                },
                compatible_surface: surface.as_ref(),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .unwrap();

        // ヘッドレス実行ではパスごとの GPU 時間を測るため、対応していればタイムスタンプクエリを有効にする
        let required_features =
            if matches!(render_target_request, RenderTargetRequest::Image { .. }) {
                adapter.features() & wgpu::Features::TIMESTAMP_QUERY
            } else {
                wgpu::Features::empty()
            };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: None,
                required_features,
                required_limits: wgpu::Limits::default(),
                // memory_hints とか今後の新しい機能はまぁデフォルトで行きましょう。
                ..Default::default()
            })
            .await
            .unwrap();

        // 復帰時や他アプリの GPU 競合時のトラブル調査のため、デバイスロストと uncaptured error を必ず記録する。
        let adapter_info = adapter.get_info();
        info!(
            "wgpu device initialized: backend={:?}, name={}, vendor={}, device_type={:?}",
            adapter_info.backend, adapter_info.name, adapter_info.vendor, adapter_info.device_type
        );
        device.set_device_lost_callback(move |reason, message| {
            error!("wgpu device lost: reason={:?}, message={}", reason, message);
        });
        device.on_uncaptured_error(Arc::new(|err| {
            warn!("wgpu uncaptured error: {}", err);
        }));

        let render_target = match render_target_request {
            RenderTargetRequest::Window { .. } => {
                let surface = surface.unwrap();
                let surface_caps = surface.get_capabilities(&adapter);
                let surface_format = surface_caps
                    .formats
                    .iter()
                    .copied()
                    .find(|f| f.is_srgb())
                    .unwrap_or(surface_caps.formats[0]);
                let config = wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    format: surface_format,
                    width: window_size.width,
                    height: window_size.height,
                    present_mode: wgpu::PresentMode::Fifo,
                    alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                    view_formats: vec![],
                    desired_maximum_frame_latency: 2,
                    color_space: wgpu::SurfaceColorSpace::Auto,
                };
                RenderTarget::Window {
                    surface,
                    surface_texture: None,
                    config,
                    needs_reconfigure_after_present: false,
                }
            }
            RenderTargetRequest::Image { window_size } => {
                let surface_texture_desc = wgpu::TextureDescriptor {
                    size: wgpu::Extent3d {
                        width: window_size.width,
                        height: window_size.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    view_formats: &[],
                    usage: wgpu::TextureUsages::COPY_SRC
                        | wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    label: None,
                };
                let surface_texture = device.create_texture(&surface_texture_desc);

                // create output buffer with proper alignment
                let padded_bytes_per_row = RenderTarget::padded_bytes_per_row(
                    window_size.width,
                    wgpu::TextureFormat::Rgba8Unorm,
                );
                let output_buffer_size =
                    (padded_bytes_per_row * window_size.height) as wgpu::BufferAddress;
                let output_buffer_desc = wgpu::BufferDescriptor {
                    size: output_buffer_size,
                    usage: wgpu::BufferUsages::COPY_DST
                        // this tells wpgu that we want to read this buffer from the cpu
                        | wgpu::BufferUsages::MAP_READ,
                    label: Some("Output Buffer"),
                    mapped_at_creation: false,
                };
                let output_buffer = device.create_buffer(&output_buffer_desc);

                RenderTarget::Image {
                    surface_texture,
                    output_buffer,
                }
            }
        };

        // 初期のパイプラインサイズは 256x256 で作成する(window_size が 0 の場合はエラーになるので)
        let initial_pipeline_size = (256, 256);

        let bg_color: wgpu::Color = if transparent_background {
            wgpu::Color::TRANSPARENT
        } else {
            color_theme.background().into()
        };
        let outline_fill_rule = editor_settings.outline_fill_rule();
        let gpu_timer = GpuTimer::new(&device, &queue);
        let rasterizer_pipeline = RasterizerPipeline::new(
            &device,
            initial_pipeline_size.0,
            initial_pipeline_size.1,
            render_target.format(),
            quarity,
            bg_color,
            outline_fill_rule,
        );

        let font_binaries = font_repository.get_fonts();
        let font_binaries = Arc::new(font_binaries);
        let ascii_override_font = font_repository.get_ascii_override_font();
        let char_width_calcurator = Arc::new(CharWidthCalculator::new_with_ascii_override(
            font_binaries.clone(),
            ascii_override_font.as_ref(),
        ));
        let glyph_vertex_buffer = GlyphVertexBuffer::new(
            font_binaries,
            ascii_override_font,
            char_width_calcurator.clone(),
        );
        let mut svg_vertex_buffer = SvgVertexBuffer::default();
        svg_vertex_buffer
            .append_svg(
                &device,
                &queue,
                crate::layout_engine::MODEL_SURFACE_SVG_KEY,
                include_str!("../asset/model_surface.svg"),
            )
            .expect("built-in model surface SVG must be valid");

        let (ui_string_sender, ui_string_receiver) = std::sync::mpsc::channel();
        let (ui_svg_sender, ui_svg_receiver) = std::sync::mpsc::channel();
        let (action_queue_sender, action_queue_receiver) = std::sync::mpsc::channel();
        let (post_action_queue_sender, post_action_queue_receiver) = std::sync::mpsc::channel();

        let wgpu::Color { r, g, b, a } = bg_color;
        let background_color = EasingPointN::new([r as f32, g as f32, b as f32, a as f32]);

        let state_context = StateContext::new(
            device,
            queue,
            char_width_calcurator,
            color_theme,
            window_size,
            editor_settings.global_direction(),
            font_repository,
        );

        let senders = Senders::new(
            ui_string_sender,
            ui_svg_sender,
            action_queue_sender,
            post_action_queue_sender,
        );

        let context = UiContext::new(state_context, senders, editor_settings);

        simple_state_callback.init(&context);

        let mut render_state = Self {
            context,
            quarity,

            render_target,

            rasterizer_pipeline,
            gpu_timer,

            glyph_vertex_buffer,
            svg_vertex_buffer,
            simple_state_callback,
            ime_cursor_anchor: ImeCursorAnchor::default(),

            background_color,
            background_image: background_image.clone(),
            shader_art: shader_art.clone(),

            ui_string_receiver,
            ui_svg_receiver,
            action_queue_receiver,
            post_action_queue_receiver,
        };

        // Set background image if provided
        if let Some(ref bg_image) = background_image {
            render_state.rasterizer_pipeline.set_background_image(
                render_state.context.device(),
                render_state.context.queue(),
                Some(bg_image),
            );
            let [r, g, b] = render_state.context.color_theme().background().get_color();
            render_state.background_color.update([r, g, b, 0.0]);
        }

        // Set shader art if provided
        if let Some(ref source) = shader_art {
            render_state
                .rasterizer_pipeline
                .set_shader_art(render_state.context.device(), Some(source));
        }

        render_state
    }

    pub(crate) fn redraw(&mut self) {
        self.resize(self.context.window_size())
    }

    pub(crate) fn change_color_theme(&mut self, color_theme: ColorTheme) {
        self.context.state_context_mut().color_theme = color_theme;
        self.context
            .update_editor_settings(|editor_settings| editor_settings.set_color_theme(color_theme));
        let [r, g, b] = self.context.color_theme().background().get_color();
        self.background_color.update([r, g, b, 1.0]);
    }

    pub(crate) fn change_global_direction(&mut self, direction: Direction) {
        self.context.set_global_direction(direction);
        self.context.update_editor_settings(|editor_settings| {
            editor_settings.set_global_direction(direction);
        });
    }

    pub(crate) fn change_outline_fill_rule(
        &mut self,
        outline_fill_rule: font_rasterizer::rasterizer_renderrer::OutlineFillRule,
    ) {
        self.context.update_editor_settings(|editor_settings| {
            editor_settings.set_outline_fill_rule(outline_fill_rule);
        });

        let bg_color = self.rasterizer_pipeline.bg_color;
        let window_size = self.context.window_size();
        self.rasterizer_pipeline = RasterizerPipeline::new(
            self.context.device(),
            window_size.width,
            window_size.height,
            self.render_target.format(),
            self.quarity,
            bg_color,
            outline_fill_rule,
        );
        self.rasterizer_pipeline.set_background_image(
            self.context.device(),
            self.context.queue(),
            self.background_image.as_ref(),
        );
        self.rasterizer_pipeline
            .set_shader_art(self.context.device(), self.shader_art.as_deref());
    }

    pub(crate) fn change_background_image(&mut self, background_image: Option<DynamicImage>) {
        let [r, g, b] = self.context.color_theme().background().get_color();
        let color = match background_image {
            Some(_) => [r, g, b, 0.9],
            None => [r, g, b, 1.0],
        };
        info!("change_background_image, color: {:?}", color);
        self.background_color.update(color);
        self.background_image = background_image;

        self.rasterizer_pipeline.set_background_image(
            self.context.device(),
            self.context.queue(),
            self.background_image.as_ref(),
        );
    }

    pub(crate) fn change_shader_art(&mut self, shader_source: Option<String>) {
        self.shader_art = shader_source;
        self.rasterizer_pipeline
            .set_shader_art(self.context.device(), self.shader_art.as_deref());
    }

    pub(crate) fn resize(&mut self, new_size: WindowSize) {
        if new_size.width > 0 && new_size.height > 0 {
            self.context.state_context_mut().window_size = new_size;

            match self.render_target {
                RenderTarget::Window {
                    ref mut surface,
                    ref mut config,
                    ..
                } => {
                    config.width = new_size.width;
                    config.height = new_size.height;
                    surface.configure(self.context.device(), config);
                }
                RenderTarget::Image {
                    ref mut surface_texture,
                    ref mut output_buffer,
                } => {
                    let surface_texture_desc = wgpu::TextureDescriptor {
                        size: wgpu::Extent3d {
                            width: new_size.width,
                            height: new_size.height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8UnormSrgb,
                        view_formats: &[],
                        usage: wgpu::TextureUsages::COPY_SRC
                            | wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        label: None,
                    };
                    *surface_texture = self.context.device().create_texture(&surface_texture_desc);

                    // create output buffer with proper alignment
                    let padded_bytes_per_row = RenderTarget::padded_bytes_per_row(
                        new_size.width,
                        wgpu::TextureFormat::Rgba8UnormSrgb,
                    );
                    let output_buffer_size =
                        (padded_bytes_per_row * new_size.height) as wgpu::BufferAddress;
                    let output_buffer_desc = wgpu::BufferDescriptor {
                        size: output_buffer_size,
                        usage: wgpu::BufferUsages::COPY_DST
                        // this tells wpgu that we want to read this buffer from the cpu
                        | wgpu::BufferUsages::MAP_READ,
                        label: Some("Output Buffer"),
                        mapped_at_creation: false,
                    };
                    *output_buffer = self.context.device().create_buffer(&output_buffer_desc);
                }
            }

            self.simple_state_callback.resize(new_size);

            let bg_color = self.rasterizer_pipeline.bg_color;
            info!(
                "rebuild rasterizer pipeline start: window={}x{}, target_format={:?}",
                new_size.width,
                new_size.height,
                self.render_target.format(),
            );
            // サイズ変更時にはパイプラインを作り直す
            self.rasterizer_pipeline = RasterizerPipeline::new(
                self.context.device(),
                new_size.width,
                new_size.height,
                self.render_target.format(),
                self.quarity,
                bg_color,
                self.context.editor_settings().outline_fill_rule(),
            );
            self.rasterizer_pipeline.set_background_image(
                self.context.device(),
                self.context.queue(),
                self.background_image.as_ref(),
            );
            self.rasterizer_pipeline
                .set_shader_art(self.context.device(), self.shader_art.as_deref());
            info!(
                "rebuild rasterizer pipeline done: window={}x{}, target_format={:?}",
                new_size.width,
                new_size.height,
                self.render_target.format(),
            );
        }
    }

    pub(crate) fn input(&mut self, event: &WindowEvent) -> InputResult {
        if let (WindowEvent::Ime(ime), Some(world)) = (event, self.simple_state_callback.world()) {
            self.ime_cursor_anchor.observe_ime_event(ime, world);
        }
        self.simple_state_callback.input(&self.context, event)
    }

    pub(crate) fn action(&mut self, action: Action) -> InputResult {
        if let Some(world) = self.simple_state_callback.world() {
            self.ime_cursor_anchor.observe(&action, world);
        }
        self.simple_state_callback.action(&self.context, action)
    }

    pub(crate) fn ime_request(&self) -> Option<ImeRequestData> {
        self.simple_state_callback.world().map(|world| {
            self.ime_cursor_anchor
                .ime_request(world, self.context.window_size())
        })
    }

    pub(crate) fn update(&mut self) {
        self.simple_state_callback.update(&self.context);
        self.context.finish_update();
        if self.background_color.in_animation() {
            let [r, g, b, a] = self.background_color.current();
            self.rasterizer_pipeline.bg_color = wgpu::Color {
                r: r as f64,
                g: g as f64,
                b: b as f64,
                a: a as f64,
            };
        }
    }

    pub(crate) async fn async_render(
        &mut self,
    ) -> Result<RenderTargetResponse, SurfaceAcquireError> {
        record_start_of_phase("render 0: append glyph");
        let mut chars = std::collections::HashSet::new();
        while let Ok(s) = self.ui_string_receiver.try_recv() {
            chars.extend(s.chars());
        }
        if !chars.is_empty()
            && let Err(e) = self.glyph_vertex_buffer.append_chars(
                self.context.device(),
                self.context.queue(),
                chars,
            )
        {
            warn!("グリフの登録に失敗: {e}");
        }

        record_start_of_phase("render 0: append svg");
        while let Ok((key, svg)) = self.ui_svg_receiver.try_recv() {
            let _ = self.svg_vertex_buffer.append_svg(
                self.context.device(),
                self.context.queue(),
                &key,
                &svg,
            );
        }

        record_start_of_phase("render 1: setup encoder");
        let mut encoder =
            self.context
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Render Encoder"),
                });

        // run all stage
        record_start_of_phase("render 2: update buffer");
        self.rasterizer_pipeline.update_buffer(self.context.queue());
        record_start_of_phase("render 2-2: create texture");
        let screen_view = self.render_target.get_screen_view()?;

        record_start_of_phase("render 3: callback render");
        let RenderData {
            camera,
            model_batches,
        } = self.simple_state_callback.render();

        record_start_of_phase("render 4: run all stage");
        let vector_vertex_buffer = self.svg_vertex_buffer.vector_vertex_buffer();
        let buffers = model_batches_to_buffers(
            &self.glyph_vertex_buffer,
            vector_vertex_buffer,
            &model_batches,
        );

        self.rasterizer_pipeline.run_all_stage(
            &mut encoder,
            self.context.device(),
            self.context.queue(),
            (
                camera.build_view_projection_matrix().to_cols_array_2d(),
                camera
                    .build_default_view_projection_matrix()
                    .to_cols_array_2d(),
            ),
            &buffers,
            screen_view,
            self.gpu_timer.as_ref(),
        );

        record_start_of_phase("render 5: submit");

        self.render_target.pre_submit(&mut encoder, &self.context);
        if let Some(timer) = &self.gpu_timer {
            timer.resolve(&mut encoder);
        }

        let submission_index = self.context.queue().submit(Some(encoder.finish()));

        let result = self
            .render_target
            .flush(&self.context, submission_index)
            .await;
        Ok(result)
    }

    pub(crate) fn shutdown(&mut self) {
        self.simple_state_callback.shutdown(&self.context);
    }

    /// 直前の `async_render` のパスごとの GPU 時間。計測できないときは None
    pub(crate) fn gpu_pass_times(&self) -> Option<GpuPassTimes> {
        self.gpu_timer.as_ref()?.read(self.context.device())
    }

    pub(crate) fn snapshot_text(&self) -> Option<String> {
        self.simple_state_callback.snapshot_text()
    }

    pub(crate) fn change_font(&mut self, font_name: Option<String>) {
        match font_name {
            Some(font_name) => {
                self.context
                    .state_context_mut()
                    .font_repository
                    .set_primary_font(&font_name);
            }
            None => {
                self.context
                    .state_context_mut()
                    .font_repository
                    .clear_primary_font();
            }
        }
        self.refresh_font_buffers();
    }

    pub(crate) fn change_ascii_override_font(&mut self, font_name: Option<String>) {
        match font_name {
            Some(font_name) => {
                self.context
                    .state_context_mut()
                    .font_repository
                    .set_ascii_override_font(&font_name);
            }
            None => {
                self.context
                    .state_context_mut()
                    .font_repository
                    .clear_ascii_override_font();
            }
        }
        self.refresh_font_buffers();
    }

    fn refresh_font_buffers(&mut self) {
        let font_binaries = self.context.font_repository().get_fonts();
        let font_binaries = Arc::new(font_binaries);
        let ascii_override_font = self.context.font_repository().get_ascii_override_font();
        let char_width_calcurator = Arc::new(CharWidthCalculator::new_with_ascii_override(
            font_binaries.clone(),
            ascii_override_font.as_ref(),
        ));

        let registerd_chars = self.glyph_vertex_buffer.registerd_chars();
        self.glyph_vertex_buffer = GlyphVertexBuffer::new(
            font_binaries,
            ascii_override_font,
            char_width_calcurator.clone(),
        );
        let _ = self.glyph_vertex_buffer.append_chars(
            self.context.device(),
            self.context.queue(),
            registerd_chars,
        );
        self.context
            .set_char_width_calculator(char_width_calcurator);
    }

    pub(crate) fn change_quarity(&mut self, quarity: Quarity) {
        if self.quarity != quarity {
            self.quarity = quarity;
            let bg_color = self.rasterizer_pipeline.bg_color;
            let window_size = self.context.window_size();
            self.rasterizer_pipeline = RasterizerPipeline::new(
                self.context.device(),
                window_size.width,
                window_size.height,
                self.render_target.format(),
                self.quarity,
                bg_color,
                self.context.editor_settings().outline_fill_rule(),
            );
            self.rasterizer_pipeline.set_background_image(
                self.context.device(),
                self.context.queue(),
                self.background_image.as_ref(),
            );
            self.rasterizer_pipeline
                .set_shader_art(self.context.device(), self.shader_art.as_deref());
        }
    }
}
