use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Receiver,
};

use font_collector::{EmojiStyle, FontRepository};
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
    InputResult, RenderData, SimpleStateCallback, caret_lens::CaretLens,
    easing_value::EasingPointN, layout_engine::ImeCursorAnchor,
    metrics_counter::record_start_of_phase,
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
    DeviceLost,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum GpuInitError {
    #[error("failed to create surface: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    #[error("no compatible GPU adapter: {0}")]
    Adapter(#[from] wgpu::RequestAdapterError),
    #[error("failed to create GPU device: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("the GPU surface has no supported formats")]
    NoSurfaceFormat,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("failed to restore GPU resources: {0}")]
    Resources(#[from] font_rasterizer::errors::FontRasterizerError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("failed to configure the GPU or recreate its pipelines: {0}")]
    Setup(#[from] wgpu::Error),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("replacement GPU device was lost during recovery")]
    DeviceLost,
}

struct GpuDevice {
    device: wgpu::Device,
    queue: wgpu::Queue,
    lost: Arc<AtomicBool>,
}

struct InitialGpu {
    instance: wgpu::Instance,
    surface: Option<wgpu::Surface<'static>>,
    gpu: GpuDevice,
    adapter: wgpu::Adapter,
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) const GPU_LOG_TARGET: &str = module_path!();

impl GpuDevice {
    async fn request_initial(
        target: &RenderTargetRequest,
        performance_mode: bool,
    ) -> Result<InitialGpu, GpuInitError> {
        // 暫定対策: 未使用バックエンドの初期化・列挙を避ける。
        // wgpu 側で改善されたらこの Windows 専用ブロックを削除する。
        // 背景: doc/llm-wiki/decisions/e2e-performance.md
        #[cfg(target_os = "windows")]
        if matches!(target, RenderTargetRequest::Window { .. })
            && wgpu::Backends::from_env().is_none()
        {
            let mut descriptor = InstanceDescriptor::new_without_display_handle_from_env();
            descriptor.backends = wgpu::Backends::VULKAN;
            match Self::request_for_target(target, descriptor, performance_mode).await {
                Ok(gpu) => return Ok(gpu),
                Err(err @ (GpuInitError::Surface(_) | GpuInitError::Adapter(_))) => {
                    warn!(
                        "Vulkan adapter initialization failed; retrying with default backends: {}",
                        err
                    );
                }
                Err(err) => return Err(err),
            }
        }

        let mut descriptor = InstanceDescriptor::new_without_display_handle_from_env();
        // Windows のサーフェスなし Vulkan 描画ではラスタライズされない既知の不具合がある。
        if cfg!(target_os = "windows") && matches!(target, RenderTargetRequest::Image { .. }) {
            descriptor.backends = wgpu::Backends::DX12;
        }
        Self::request_for_target(target, descriptor, performance_mode).await
    }

    async fn request_for_target(
        target: &RenderTargetRequest,
        descriptor: InstanceDescriptor,
        performance_mode: bool,
    ) -> Result<InitialGpu, GpuInitError> {
        let instance = wgpu::Instance::new(descriptor);
        let surface = match target {
            RenderTargetRequest::Window { window } => {
                Some(instance.create_surface(window.clone())?)
            }
            RenderTargetRequest::Image { .. } => None,
        };
        let (gpu, adapter) = Self::request(&instance, surface.as_ref(), performance_mode).await?;
        Ok(InitialGpu {
            instance,
            surface,
            gpu,
            adapter,
        })
    }

    async fn request(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        performance_mode: bool,
    ) -> Result<(Self, wgpu::Adapter), GpuInitError> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: if performance_mode {
                    wgpu::PowerPreference::HighPerformance
                } else {
                    wgpu::PowerPreference::default()
                },
                compatible_surface: surface,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await?;
        let required_features = if surface.is_none() {
            adapter.features() & wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features,
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            })
            .await?;

        let adapter_info = adapter.get_info();
        info!(
            "wgpu device initialized: backend={:?}, name={}, vendor={}, device_type={:?}",
            adapter_info.backend, adapter_info.name, adapter_info.vendor, adapter_info.device_type
        );
        let lost = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&lost);
        device.set_device_lost_callback(move |reason, message| {
            signal.store(true, Ordering::Release);
            error!("wgpu device lost: reason={:?}, message={}", reason, message);
        });
        device.on_uncaptured_error(Arc::new(|err| {
            warn!("wgpu uncaptured error: {}", err);
        }));

        Ok((
            Self {
                device,
                queue,
                lost,
            },
            adapter,
        ))
    }
}

enum RenderTarget {
    Window {
        surface: Option<wgpu::Surface<'static>>,
        surface_texture: Option<wgpu::SurfaceTexture>,
        config: wgpu::SurfaceConfiguration,
        needs_reconfigure_after_present: bool,
    },
    Image {
        surface_texture: wgpu::Texture,
        output_buffer: wgpu::Buffer,
    },
}

impl Drop for RenderTarget {
    fn drop(&mut self) {
        self.release_frame();
    }
}

impl RenderTarget {
    fn release_frame(&mut self) {
        if let Self::Window {
            surface_texture, ..
        } = self
            && let Some(frame) = surface_texture.take()
        {
            // 喪失済みの Device では discard が失敗するため、Surface の解放前に
            // Vulkan のフレームが保持するスワップチェーンの同期オブジェクトを手放す。
            frame.texture.destroy();
        }
    }

    fn window(
        surface: wgpu::Surface<'static>,
        adapter: &wgpu::Adapter,
        size: WindowSize,
    ) -> Result<Self, GpuInitError> {
        let caps = surface.get_capabilities(adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::has_srgb_suffix)
            .or_else(|| caps.formats.first().copied())
            .ok_or(GpuInitError::NoSurfaceFormat)?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width,
            height: size.height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: wgpu::CompositeAlphaMode::Opaque,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        Ok(Self::Window {
            surface: Some(surface),
            surface_texture: None,
            config,
            needs_reconfigure_after_present: false,
        })
    }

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
                let surface = surface.as_ref().ok_or(SurfaceAcquireError::DeviceLost)?;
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
        device_lost: &AtomicBool,
    ) -> RenderTargetResponse {
        match self {
            RenderTarget::Window {
                surface,
                surface_texture,
                config,
                needs_reconfigure_after_present,
            } => {
                let frame = surface_texture.take().unwrap();
                let texture = frame.texture.clone();
                context.queue().present(frame);
                if device_lost.load(Ordering::Acquire) {
                    texture.destroy();
                } else if std::mem::take(needs_reconfigure_after_present)
                    && let Some(surface) = surface
                {
                    surface.configure(context.device(), config);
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
    device_lost: Arc<AtomicBool>,
    #[cfg(not(target_arch = "wasm32"))]
    instance: wgpu::Instance,
    #[cfg(not(target_arch = "wasm32"))]
    performance_mode: bool,

    rasterizer_pipeline: RasterizerPipeline,
    /// ヘッドレス実行で TIMESTAMP_QUERY が使えるときだけ Some
    gpu_timer: Option<GpuTimer>,
    glyph_vertex_buffer: GlyphVertexBuffer,
    svg_vertex_buffer: SvgVertexBuffer,

    simple_state_callback: Box<dyn SimpleStateCallback>,
    ime_cursor_anchor: ImeCursorAnchor,
    caret_lens: CaretLens,
    /// ウィンドウ上のマウスポインタの位置（物理ピクセル）。ウィンドウ外なら None
    pointer_position: Option<glam::Vec2>,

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

        let InitialGpu {
            instance,
            surface,
            gpu:
                GpuDevice {
                    device,
                    queue,
                    lost,
                },
            adapter,
        } = GpuDevice::request_initial(&render_target_request, performance_mode)
            .await
            .expect("failed to initialize GPU");
        // wasm では GPU 復旧を行わないため instance を保持しない
        #[cfg(target_arch = "wasm32")]
        let _ = instance;

        let render_target = match render_target_request {
            RenderTargetRequest::Window { .. } => {
                RenderTarget::window(surface.unwrap(), &adapter, window_size)
                    .expect("failed to initialize GPU surface")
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
                    texture_binding_view_dimension: None,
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
            &queue,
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
            device_lost: lost,
            #[cfg(not(target_arch = "wasm32"))]
            instance,
            #[cfg(not(target_arch = "wasm32"))]
            performance_mode,

            rasterizer_pipeline,
            gpu_timer,

            glyph_vertex_buffer,
            svg_vertex_buffer,
            simple_state_callback,
            ime_cursor_anchor: ImeCursorAnchor::default(),
            caret_lens: CaretLens::default(),
            pointer_position: None,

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

    pub(crate) fn device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn recover_window_gpu(
        &mut self,
        window: Arc<Box<dyn Window>>,
        size: PhysicalSize<u32>,
    ) -> Result<(), GpuInitError> {
        pollster::block_on(
            self.restore_window_gpu(window, WindowSize::new(size.width, size.height)),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn restore_window_gpu(
        &mut self,
        window: Arc<Box<dyn Window>>,
        size: WindowSize,
    ) -> Result<(), GpuInitError> {
        self.render_target.release_frame();
        if let RenderTarget::Window { surface, .. } = &mut self.render_target {
            // 同じウィンドウに新しいスワップチェーンを作る前に古いものを解放する。
            surface.take();
        }

        // インスタンスを共有し、描画インスタンスが Device の識別子で世代を区別できるようにする。
        let surface = self.instance.create_surface(window)?;
        let (
            GpuDevice {
                device,
                queue,
                lost,
            },
            adapter,
        ) = GpuDevice::request(&self.instance, Some(&surface), self.performance_mode).await?;
        let target = RenderTarget::window(surface, &adapter, size)?;
        let out_of_memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        if let RenderTarget::Window {
            surface: Some(surface),
            config,
            ..
        } = &target
        {
            surface.configure(&device, config);
        }
        let pipeline = self.create_pipeline(&device, &queue, size, target.format());
        let resources = self
            .glyph_vertex_buffer
            .restore_device(&device, &queue)
            .and_then(|()| self.svg_vertex_buffer.restore_device(&device, &queue));
        // 復旧時の書き込みエラーを新しいデバイスへ切り替える前に捕捉する。
        if resources.is_ok() && !lost.load(Ordering::Acquire) {
            queue.submit([]);
        }
        let validation = validation.pop().await;
        let internal = internal.pop().await;
        let out_of_memory = out_of_memory.pop().await;
        if let Some(err) = validation.or(internal).or(out_of_memory) {
            return Err(err.into());
        }
        if lost.load(Ordering::Acquire) {
            return Err(GpuInitError::DeviceLost);
        }
        resources?;

        let state_context = self.context.state_context_mut();
        state_context.device = device;
        state_context.queue = queue;
        if state_context.window_size != size {
            state_context.window_size = size;
            self.simple_state_callback.resize(size);
        }
        self.rasterizer_pipeline = pipeline;
        self.render_target = target;
        self.device_lost = lost;
        Ok(())
    }

    fn create_pipeline(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: WindowSize,
        format: wgpu::TextureFormat,
    ) -> RasterizerPipeline {
        let mut pipeline = RasterizerPipeline::new(
            device,
            queue,
            size.width,
            size.height,
            format,
            self.quarity,
            self.rasterizer_pipeline.bg_color,
            self.context.editor_settings().outline_fill_rule(),
        );
        pipeline.set_background_image(device, queue, self.background_image.as_ref());
        pipeline.set_shader_art(device, self.shader_art.as_deref());
        pipeline
    }

    fn rebuild_pipeline(&mut self) {
        self.rasterizer_pipeline = self.create_pipeline(
            self.context.device(),
            self.context.queue(),
            self.context.window_size(),
            self.render_target.format(),
        );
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

        self.rebuild_pipeline();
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
                    surface: Some(ref mut surface),
                    ref mut config,
                    ..
                } => {
                    config.width = new_size.width;
                    config.height = new_size.height;
                    surface.configure(self.context.device(), config);
                }
                RenderTarget::Window { surface: None, .. } => {
                    error!("Cannot resize: no GPU surface");
                    return;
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
                        texture_binding_view_dimension: None,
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

            info!(
                "rebuild rasterizer pipeline start: window={}x{}, target_format={:?}",
                new_size.width,
                new_size.height,
                self.render_target.format(),
            );
            // サイズ変更時にはパイプラインを作り直す
            self.rebuild_pipeline();
            info!(
                "rebuild rasterizer pipeline done: window={}x{}, target_format={:?}",
                new_size.width,
                new_size.height,
                self.render_target.format(),
            );
        }
    }

    pub(crate) fn input(&mut self, event: &WindowEvent) -> InputResult {
        match event {
            WindowEvent::PointerMoved { position, .. } => {
                self.set_pointer_position(Some(glam::Vec2::new(
                    position.x as f32,
                    position.y as f32,
                )));
            }
            WindowEvent::PointerLeft { .. } => self.set_pointer_position(None),
            _ => {}
        }
        if let (WindowEvent::Ime(ime), Some(world)) = (event, self.simple_state_callback.world()) {
            self.ime_cursor_anchor.observe_ime_event(ime, world);
        }
        self.simple_state_callback.input(&self.context, event)
    }

    pub(crate) fn set_pointer_position(&mut self, position: Option<glam::Vec2>) {
        self.pointer_position = position;
        if let Some(position) = position
            && let Some(world) = self.simple_state_callback.world_mut()
        {
            world.pointer_hover(position, self.context.window_size());
        }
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
        if self.device_lost() {
            return Err(SurfaceAcquireError::DeviceLost);
        }
        record_start_of_phase("render: acquire target");
        let screen_view = self.render_target.get_screen_view()?;
        if self.device_lost() {
            return Err(SurfaceAcquireError::DeviceLost);
        }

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
        if self.device_lost() {
            return Err(SurfaceAcquireError::DeviceLost);
        }

        record_start_of_phase("render 0: append svg");
        while let Ok((key, svg)) = self.ui_svg_receiver.try_recv() {
            if let Err(err) = self.svg_vertex_buffer.append_svg(
                self.context.device(),
                self.context.queue(),
                &key,
                &svg,
            ) {
                warn!("SVG の登録に失敗 ({key}): {err}");
            }
            if self.device_lost() {
                return Err(SurfaceAcquireError::DeviceLost);
            }
        }
        if self.device_lost() {
            return Err(SurfaceAcquireError::DeviceLost);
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
        self.update_caret_lens();
        self.rasterizer_pipeline.update_buffer(self.context.queue());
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
        if self.device_lost() {
            return Err(SurfaceAcquireError::DeviceLost);
        }

        let result = self
            .render_target
            .flush(
                &self.context,
                submission_index.expect("submission index missing"),
                &self.device_lost,
            )
            .await;
        if self.device_lost() {
            Err(SurfaceAcquireError::DeviceLost)
        } else {
            Ok(result)
        }
    }

    pub(crate) fn shutdown(&mut self) {
        self.simple_state_callback.shutdown(&self.context);
    }

    fn update_caret_lens(&mut self) {
        let mode = self.context.editor_settings().caret_lens;
        let (area, view_projection) = match self.simple_state_callback.world() {
            Some(world) => (
                world.ime_cursor_area(),
                world.camera().build_view_projection_matrix(),
            ),
            None => (None, glam::Mat4::IDENTITY),
        };
        let lens = self.caret_lens.update(
            mode,
            area,
            self.pointer_position,
            view_projection,
            self.context.window_size(),
        );
        self.rasterizer_pipeline.set_screen_lens(lens);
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

    pub(crate) fn change_emoji_style(&mut self, style: EmojiStyle) {
        let font_repository = &mut self.context.state_context_mut().font_repository;
        if font_repository.emoji_style() == style {
            return;
        }
        font_repository.set_emoji_style(style);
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
        if let Err(err) = self.glyph_vertex_buffer.append_chars(
            self.context.device(),
            self.context.queue(),
            registerd_chars,
        ) {
            warn!("フォント切り替え後のグリフの登録に失敗: {err}");
        }
        self.context
            .set_char_width_calculator(char_width_calcurator);
    }

    pub(crate) fn change_quarity(&mut self, quarity: Quarity) {
        if self.quarity != quarity {
            self.quarity = quarity;
            self.rebuild_pipeline();
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use crate::{Camera, RenderRateAdjuster};
    use font_rasterizer::{
        glyph_instances::GlyphInstances,
        vector_instances::{InstanceAttributes, VectorInstances},
    };
    use winit::{
        application::ApplicationHandler,
        event_loop::{ActiveEventLoop, EventLoop},
        platform::windows::EventLoopBuilderExtWindows,
        window::WindowAttributes,
    };

    #[test]
    #[ignore = "GPU が必要"]
    fn initial_headless_gpu_preserves_dx12_override() {
        let initial = pollster::block_on(GpuDevice::request_initial(
            &RenderTargetRequest::Image {
                window_size: WindowSize::new(128, 128),
            },
            false,
        ))
        .unwrap();
        assert_eq!(initial.adapter.get_info().backend, wgpu::Backend::Dx12);
    }

    struct Editor {
        camera: Camera,
        text: String,
        glyph: Option<GlyphInstances>,
        svg: Option<VectorInstances<String>>,
    }

    impl SimpleStateCallback for Editor {
        fn init(&mut self, context: &UiContext) {
            self.text.clear();
            let mut glyph = GlyphInstances::new('A', context.device());
            glyph.push(InstanceAttributes::default());
            self.glyph = Some(glyph);
            context.register_string("A".into());

            let mut svg = VectorInstances::new("test".into(), context.device());
            svg.push(InstanceAttributes::default());
            self.svg = Some(svg);
            context.register_svg(
                "test".into(),
                include_str!("../asset/model_surface.svg").into(),
            );
        }

        fn resize(&mut self, _: WindowSize) {}

        fn update(&mut self, context: &UiContext) {
            self.glyph
                .as_mut()
                .unwrap()
                .update_buffer(context.device(), context.queue());
            self.svg
                .as_mut()
                .unwrap()
                .update_buffer(context.device(), context.queue());
        }

        fn input(&mut self, _: &UiContext, _: &WindowEvent) -> InputResult {
            InputResult::Noop
        }

        fn action(&mut self, _: &UiContext, action: Action) -> InputResult {
            if let Action::ImeInput(text) = action {
                self.text.push_str(&text);
            }
            InputResult::InputConsumed
        }

        fn render(&mut self) -> RenderData<'_> {
            RenderData::single_batch(
                &self.camera,
                self.glyph.iter().collect(),
                self.svg.iter().collect(),
                vec![],
                vec![],
            )
        }

        fn snapshot_text(&self) -> Option<String> {
            Some(self.text.clone())
        }

        fn shutdown(&mut self, _: &UiContext) {}
    }

    #[test]
    #[ignore = "ウィンドウと GPU が必要"]
    fn lost_device_recovers_without_resetting_editor() {
        struct Test;

        impl ApplicationHandler for Test {
            fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
                let mut fonts = FontRepository::default();
                fonts.add_fallback_font_from_binary(
                    include_bytes!("../../fonts/BIZUDMincho-Regular.ttf").to_vec(),
                    None,
                );
                let size = WindowSize::new(128, 128);
                let window = Arc::new(
                    event_loop
                        .create_window(
                            WindowAttributes::default()
                                .with_visible(false)
                                .with_surface_size(PhysicalSize::new(size.width, size.height)),
                        )
                        .unwrap(),
                );
                let mut state = pollster::block_on(RenderState::new(
                    RenderTargetRequest::Window {
                        window: window.clone(),
                    },
                    Quarity::Middle,
                    ColorTheme::SolarizedDark,
                    Box::new(Editor {
                        camera: Camera::basic(size),
                        text: String::new(),
                        glyph: None,
                        svg: None,
                    }),
                    fonts,
                    false,
                    false,
                    None,
                    None,
                ));
                let selected_backend = state.context.device().adapter_info().backend;
                let expected_backends = wgpu::Backends::from_env().unwrap_or_else(|| {
                    if selected_backend == wgpu::Backend::Vulkan {
                        wgpu::Backends::VULKAN
                    } else {
                        wgpu::Backends::all()
                    }
                });
                assert!(expected_backends.contains(selected_backend.into()));
                let adapters =
                    pollster::block_on(state.instance.enumerate_adapters(wgpu::Backends::all()));
                assert!(!adapters.is_empty());
                assert!(adapters.iter().all(|adapter| {
                    expected_backends.contains(adapter.get_info().backend.into())
                }));
                state.resize(size);
                state.action(Action::ImeInput("unsaved edit".into()));
                state.update();
                pollster::block_on(state.async_render()).unwrap();

                let old_device = state.context.device().clone();
                old_device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .unwrap();
                old_device.destroy();
                old_device.poll(wgpu::PollType::Poll).unwrap();
                assert!(matches!(
                    pollster::block_on(state.async_render()),
                    Err(SurfaceAcquireError::DeviceLost)
                ));

                let mut attributes = crate::AppAttributes {
                    render_rate_adjuster: RenderRateAdjuster::new(120, 5),
                    surface_configured: true,
                    state,
                    gpu_recovery: crate::GpuRecovery::Ready,
                    flags: crate::Flags::DEFAULT,
                    last_ime_request: None,
                };
                assert!(attributes.ensure_gpu(&window));
                let state = &mut attributes.state;
                let device = state.context.device().clone();
                assert_ne!(device, old_device);
                assert_eq!(state.snapshot_text().as_deref(), Some("unsaved edit"));
                assert!(state.glyph_vertex_buffer.registerd_chars().contains(&'A'));
                assert!(
                    state
                        .svg_vertex_buffer
                        .vector_vertex_buffer()
                        .has_key(&"test".into())
                );

                let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
                state.update();
                pollster::block_on(state.async_render()).unwrap();
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                assert!(pollster::block_on(validation.pop()).is_none());

                // スワップチェーンのイメージを取得済みのフレームで喪失しても、
                // 古い Surface を解放してアプリを閉じられることを確認する。
                drop(state.render_target.get_screen_view().unwrap());
                device.destroy();
                device.poll(wgpu::PollType::Poll).unwrap();
                state
                    .recover_window_gpu(window.clone(), window.surface_size())
                    .unwrap();
                state.update();
                pollster::block_on(state.async_render()).unwrap();

                let device = state.context.device().clone();
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                device.destroy();
                device.poll(wgpu::PollType::Poll).unwrap();
                // イベントループがまだ復旧後の描画成功を確認していない間は再試行しない。
                assert!(!attributes.ensure_gpu(&window));
                assert_eq!(attributes.state.context.device(), &device);
                assert!(!attributes.ensure_gpu(&window));
                event_loop.exit();
            }

            fn window_event(
                &mut self,
                _: &dyn ActiveEventLoop,
                _: winit::window::WindowId,
                _: WindowEvent,
            ) {
            }
        }

        EventLoop::builder()
            .with_any_thread(true)
            .build()
            .unwrap()
            .run_app(Box::new(Test))
            .unwrap();
    }
}
