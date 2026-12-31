pub mod action;
pub mod action_recorder;
pub mod camera;
mod caret_lens;
pub mod easing_value;
pub mod editor_settings;
pub mod headless;
pub mod layout_engine;
mod metrics_counter;
mod render_rate_adjuster;
mod render_state;
mod retiring;
pub use retiring::FadeOut;
mod text_instances;
pub mod ui;
pub mod ui_context;

pub use render_state::RenderTargetResponse;
use text_instances::BorderType;
use ui::caret_char;

use std::sync::Arc;
#[cfg(target_arch = "wasm32")]
use std::sync::mpsc::{Receiver, Sender};

use camera::Camera;
use editor_settings::EditorSettings;
use font_rasterizer::{
    color_theme::ColorTheme,
    context::WindowSize,
    glyph_instances::GlyphInstances,
    glyph_vertex_buffer::Direction,
    rasterizer_pipeline::Quarity,
    rasterizer_renderrer::OutlineFillRule,
    time::{ClockMode, increment_fixed_clock, set_clock_mode},
    vector_instances::VectorInstances,
};
use render_state::{RenderState, RenderTargetRequest, SurfaceAcquireError};
use ui_context::UiContext;

use crate::{
    metrics_counter::{print_metrics_to_stdout, record_start_of_phase},
    render_rate_adjuster::RenderRateAdjuster,
};

use bitflags::bitflags;
use font_collector::{EmojiStyle, FontRepository};
use image::{DynamicImage, ImageBuffer, Rgba};
use web_time::Duration;

use stroke_parser::Action;
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, KeyEvent, WindowEvent},
    event_loop::EventLoop,
    icon::Icon,
    keyboard::{Key, NamedKey},
    monitor::Fullscreen,
    window::{ImeCapabilities, ImeEnableRequest, ImeRequestData, Window, WindowAttributes},
};

#[cfg(target_arch = "wasm32")]
type InitializedState = (RenderState, WindowSize, Flags);

struct App {
    support: Option<SimpleStateSupport>,
    window: Option<Arc<Box<dyn Window>>>,
    attributes: Option<AppAttributes>,
    #[cfg(target_arch = "wasm32")]
    state_sender_receiver: (Sender<InitializedState>, Receiver<InitializedState>),
}

struct AppAttributes {
    render_rate_adjuster: RenderRateAdjuster,
    surface_configured: bool,
    state: RenderState,
    gpu_recovery: GpuRecovery,
    flags: Flags,
    last_ime_request: Option<ImeRequestData>,
}

#[derive(PartialEq, Eq)]
enum GpuRecovery {
    Ready,
    #[cfg(not(target_arch = "wasm32"))]
    AwaitingFrame,
    Unavailable,
}

impl AppAttributes {
    fn ensure_gpu(&mut self, window: &Arc<Box<dyn Window>>) -> bool {
        if self.gpu_recovery == GpuRecovery::Unavailable {
            return false;
        }
        if !self.state.device_lost() {
            return true;
        }

        #[cfg(not(target_arch = "wasm32"))]
        if self.gpu_recovery == GpuRecovery::Ready {
            let size = window.surface_size();
            if size.width == 0 || size.height == 0 {
                return false;
            }
            log::info!(target: render_state::GPU_LOG_TARGET, "Reinitializing GPU after device loss");
            match self.state.recover_window_gpu(window.clone(), size) {
                Ok(()) => {
                    self.gpu_recovery = GpuRecovery::AwaitingFrame;
                    self.surface_configured = true;
                    self.last_ime_request = None;
                    window.request_redraw();
                    return true;
                }
                Err(err) => log::error!("GPU reinitialization failed: {err}"),
            }
        } else {
            log::error!("Replacement GPU device was lost before presenting a frame");
        }

        self.mark_gpu_unavailable(window.as_ref().as_ref());
        false
    }

    fn mark_gpu_unavailable(&mut self, window: &dyn Window) {
        self.gpu_recovery = GpuRecovery::Unavailable;
        #[cfg(not(target_arch = "wasm32"))]
        {
            window.set_fullscreen(None);
            window.set_decorations(true);
        }
        window.set_title(&format!(
            "{} — GPU を復旧できません。ウィンドウを閉じて再起動してください",
            window.title()
        ));
    }
}

impl ApplicationHandler for App {
    fn can_create_surfaces(&mut self, event_loop: &dyn winit::event_loop::ActiveEventLoop) {
        let SimpleStateSupport {
            window_icon,
            window_title,
            window_size,
            callback,
            quarity,
            color_theme,
            flags,
            font_repository,
            performance_mode,
            background_image,
            shader_art,
        } = self.support.take().expect("Support is not set");
        #[allow(unused_mut)]
        let mut window_attributes = WindowAttributes::default()
            .with_window_icon(window_icon.clone())
            .with_title(window_title.to_string())
            .with_surface_size(winit::dpi::LogicalSize {
                width: window_size.width,
                height: window_size.height,
            })
            .with_transparent(flags.contains(Flags::TRANCEPARENT))
            .with_decorations(!flags.contains(Flags::NO_TITLEBAR));

        #[cfg(target_arch = "wasm32")]
        {
            use wasm_bindgen::JsCast;
            use winit::platform::web::WindowAttributesWeb;

            let target_canvas = web_sys::window()
                .and_then(|win| win.document())
                .and_then(|doc| doc.get_element_by_id("kashikishi-area"))
                .map(|canvas| canvas.unchecked_into());

            let window_attributes_web = WindowAttributesWeb::default().with_canvas(target_canvas);

            window_attributes =
                window_attributes.with_platform_attributes(Box::new(window_attributes_web));
        }

        self.attributes = match event_loop.create_window(window_attributes) {
            Ok(window) => {
                #[cfg(target_os = "macos")]
                {
                    // macOS では Option キーを Alt として扱う設定を有効にする
                    use winit::platform::macos::WindowExtMacOS;
                    window.set_option_as_alt(winit::platform::macos::OptionAsAlt::Both);
                }

                if let Some(req) =
                    ImeEnableRequest::new(ime_capabilities(), ime_request_data(window_size))
                    && let Err(err) =
                        window.request_ime_update(winit::window::ImeRequest::Enable(req))
                {
                    log::warn!("Could not enable IME: {err}");
                };
                let window = Arc::new(window);
                self.window.replace(window.clone());

                #[cfg(not(target_arch = "wasm32"))]
                {
                    let state = futures::executor::block_on(RenderState::new(
                        RenderTargetRequest::Window {
                            window: window.clone(),
                        },
                        quarity,
                        color_theme,
                        callback,
                        font_repository,
                        performance_mode,
                        flags.contains(Flags::TRANCEPARENT),
                        background_image,
                        shader_art,
                    ));

                    // focus があるときは 120 FPS ぐらいまで出してもいいが focus が無い時は 5 FPS 程度にする。(GPU の負荷が高いので)
                    let render_rate_adjuster = RenderRateAdjuster::new(
                        120,
                        if flags.contains(Flags::SLEEP_WHEN_FOCUS_LOST) {
                            5
                        } else {
                            120
                        },
                    );
                    let surface_configured = false;
                    // macOS では起動直後に resize イベントが発生せずに Surface が初期化できないので強制的に Surface のサイズを設定する
                    #[cfg(target_os = "macos")]
                    {
                        use winit::dpi::{LogicalSize, Size::Logical};

                        window.request_redraw();
                        let _ = window.request_surface_size(Logical(LogicalSize {
                            width: window_size.width as f64 * 0.99,
                            height: window_size.height as f64 * 0.99,
                        }));
                        let _ = window.request_surface_size(Logical(LogicalSize {
                            width: window_size.width as f64,
                            height: window_size.height as f64,
                        }));
                    }
                    Some(AppAttributes {
                        render_rate_adjuster,
                        surface_configured,
                        state,
                        gpu_recovery: GpuRecovery::Ready,
                        flags,
                        last_ime_request: None,
                    })
                }

                #[cfg(target_arch = "wasm32")]
                {
                    let sender = self.state_sender_receiver.0.clone();
                    let proxy = event_loop.create_proxy();

                    wasm_bindgen_futures::spawn_local(async move {
                        let state = RenderState::new(
                            RenderTargetRequest::Window { window },
                            quarity,
                            color_theme,
                            callback,
                            font_repository,
                            performance_mode,
                            flags.contains(Flags::TRANCEPARENT),
                            background_image,
                            shader_art,
                        )
                        .await;

                        sender.send((state, window_size, flags)).unwrap();
                        proxy.wake_up();
                    });

                    None
                }
            }
            Err(err) => {
                eprintln!("error creating window: {err}");
                event_loop.exit();
                return;
            }
        };
    }

    #[cfg(target_arch = "wasm32")]
    fn proxy_wake_up(&mut self, _event_loop: &dyn winit::event_loop::ActiveEventLoop) {
        let Some(window) = &self.window else {
            return;
        };

        if let Ok((state, window_size, flags)) = self.state_sender_receiver.1.try_recv() {
            use winit::dpi::PhysicalSize;

            let render_rate_adjuster = RenderRateAdjuster::new(120, 5);
            let surface_configured = false;

            self.attributes = Some(AppAttributes {
                render_rate_adjuster,
                surface_configured,
                state,
                gpu_recovery: GpuRecovery::Ready,
                flags,
                last_ime_request: None,
            });
            let _ = window.request_surface_size(
                PhysicalSize::new(window_size.width, window_size.height).into(),
            );
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &dyn winit::event_loop::ActiveEventLoop,
        window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let Some(attributes) = &mut self.attributes else {
            return;
        };
        let Some(window) = &self.window else {
            return;
        };
        let self_window_id = window.id();
        if window_id != self_window_id {
            return;
        }
        if matches!(event, WindowEvent::CloseRequested)
            && (attributes.state.device_lost()
                || attributes.gpu_recovery == GpuRecovery::Unavailable)
        {
            attributes.state.shutdown();
            event_loop.exit();
            return;
        }
        if !attributes.ensure_gpu(window) {
            return;
        }

        let AppAttributes {
            render_rate_adjuster,
            surface_configured,
            state,
            flags,
            last_ime_request,
            gpu_recovery,
        } = attributes;

        record_start_of_phase("state input");
        let input_result = state.input(&event);
        #[cfg(target_arch = "wasm32")]
        let redraw_after_input = matches!(input_result, InputResult::InputConsumed);

        match input_result {
            InputResult::InputConsumed => {
                // state 内で処理が行われたので何もしない
            }
            InputResult::SendExit => {
                print_metrics_to_stdout();
                state.shutdown();
                event_loop.exit()
            }
            InputResult::ToggleFullScreen => {
                if flags.contains(Flags::FULL_SCREEN) {
                    match window.fullscreen() {
                        Some(_) => window.set_fullscreen(None),
                        None => window.set_fullscreen(Some(Fullscreen::Borderless(None))),
                    }
                }
            }
            InputResult::SetFullScreen(full_screen) => {
                if flags.contains(Flags::FULL_SCREEN) && full_screen {
                    window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                } else {
                    window.set_fullscreen(None);
                }
            }
            InputResult::ToggleDecorations => {
                window.set_decorations(!window.is_decorated());
            }
            InputResult::ChangeColorTheme(color_theme) => {
                state.change_color_theme(color_theme);
            }
            InputResult::ChangeBackgroundImage(dynamic_image) => {
                state.change_background_image(dynamic_image);
            }
            InputResult::ChangeShaderArt(shader_source) => {
                state.change_shader_art(shader_source);
            }
            InputResult::ChangeFont(font_name) => {
                state.change_font(font_name);
            }
            InputResult::ChangeAsciiOverrideFont(font_name) => {
                state.change_ascii_override_font(font_name);
            }
            InputResult::ChangeEmojiStyle(style) => {
                state.change_emoji_style(style);
            }
            InputResult::ChangeGlobalDirection(direction) => {
                state.change_global_direction(direction);
            }
            InputResult::ChangeOutlineFillRule(outline_fill_rule) => {
                state.change_outline_fill_rule(outline_fill_rule);
            }
            InputResult::ChangeWindowSize(window_size) => {
                state.resize(window_size);
            }
            InputResult::ChangeQuarity(quarity) => {
                state.change_quarity(quarity);
            }
            InputResult::Noop => {
                match event {
                    WindowEvent::CloseRequested => {
                        print_metrics_to_stdout();
                        state.shutdown();
                        event_loop.exit();
                    }
                    WindowEvent::KeyboardInput {
                        event:
                            KeyEvent {
                                state: ElementState::Pressed,
                                logical_key: Key::Named(NamedKey::Escape),
                                ..
                            },
                        ..
                    } if flags.contains(Flags::EXIT_ON_ESC) => {
                        print_metrics_to_stdout();
                        state.shutdown();
                        event_loop.exit();
                    }
                    WindowEvent::KeyboardInput {
                        event:
                            KeyEvent {
                                state: ElementState::Pressed,
                                logical_key: Key::Named(NamedKey::F11),
                                ..
                            },
                        ..
                    } if flags.contains(Flags::FULL_SCREEN) => match window.fullscreen() {
                        Some(_) => window.set_fullscreen(None),
                        None => window.set_fullscreen(Some(Fullscreen::Borderless(None))),
                    },
                    WindowEvent::Focused(focused) => {
                        render_rate_adjuster.change_focus(focused);
                        if focused {
                            *last_ime_request = None;
                        }
                    }
                    WindowEvent::SurfaceResized(physical_size) => {
                        *surface_configured = true;
                        let PhysicalSize { width, height } = physical_size;
                        record_start_of_phase("state resize");
                        let window_size = WindowSize::new(width, height);
                        state.resize(window_size);
                        *last_ime_request = None;
                    }
                    WindowEvent::ScaleFactorChanged { .. } => {
                        *last_ime_request = None;
                    }
                    WindowEvent::RedrawRequested => {
                        if !*surface_configured {
                            return;
                        }
                        window.request_redraw();

                        record_start_of_phase("state update");
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            if let Some(idle_time) = render_rate_adjuster.idle_time() {
                                std::thread::sleep(idle_time);
                                return;
                            }
                        }
                        state.update();
                        record_start_of_phase("state render");
                        let frame = futures::executor::block_on(state.async_render());
                        if state.device_lost() {
                            attributes.ensure_gpu(window);
                            return;
                        }
                        match frame {
                            Ok(_) => {
                                #[cfg(not(target_arch = "wasm32"))]
                                if *gpu_recovery == GpuRecovery::AwaitingFrame {
                                    log::info!(target: render_state::GPU_LOG_TARGET, "GPU reinitialization complete");
                                }
                                *gpu_recovery = GpuRecovery::Ready;
                            }
                            // Reconfigure the surface if it's lost or outdated
                            Err(SurfaceAcquireError::Lost | SurfaceAcquireError::Outdated) => {
                                state.redraw()
                            }
                            // 取得に失敗したフレームはスキップして次フレームへ進む
                            Err(SurfaceAcquireError::Timeout | SurfaceAcquireError::Occluded) => {
                                log::warn!("Surface unavailable (timeout or occluded)")
                            }
                            Err(SurfaceAcquireError::Validation) => {
                                #[cfg(not(target_arch = "wasm32"))]
                                if *gpu_recovery == GpuRecovery::AwaitingFrame {
                                    log::error!(
                                        "Recovered GPU returned a surface validation error"
                                    );
                                    attributes.mark_gpu_unavailable(window.as_ref().as_ref());
                                    return;
                                }
                                log::warn!("Surface validation error")
                            }
                            Err(SurfaceAcquireError::DeviceLost) => {
                                attributes.ensure_gpu(window);
                                return;
                            }
                        }
                        // 1 フレームごとに時計を更新する(時計のモードが StepByStep の場合のみ意味がある)
                        increment_fixed_clock(Duration::ZERO);
                        // 次のフレームの最初に action を処理するケースがある
                        // 主なケースとしては、大量の文字を入力後にレイアウトを変更するケース。
                        // この場合 render 後に post_action_queue_receiver にたまった action を処理するのが良い。
                        while let Ok(action) = state.post_action_queue_receiver.try_recv() {
                            let _ = state.action(action);
                            if state.device_lost() {
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        if redraw_after_input {
            window.request_redraw();
        }
        // input イベント後に連鎖して action が発生するケースがあるのでここで処理していく
        if state.device_lost() {
            attributes.ensure_gpu(window);
            return;
        }
        while let Ok(action) = state.action_queue_receiver.try_recv() {
            match state.action(action) {
                InputResult::InputConsumed => {
                    // state 内で処理が行われたので何もしない
                }
                InputResult::SendExit => {
                    print_metrics_to_stdout();
                    state.shutdown();
                    event_loop.exit()
                }
                InputResult::ToggleFullScreen => {
                    if flags.contains(Flags::FULL_SCREEN) {
                        match window.fullscreen() {
                            Some(_) => window.set_fullscreen(None),
                            None => window.set_fullscreen(Some(Fullscreen::Borderless(None))),
                        }
                    }
                }
                InputResult::SetFullScreen(full_screen) => {
                    if flags.contains(Flags::FULL_SCREEN) && full_screen {
                        window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                    } else {
                        window.set_fullscreen(None);
                    }
                }
                InputResult::ChangeColorTheme(color_theme) => {
                    state.change_color_theme(color_theme);
                }
                InputResult::ChangeBackgroundImage(dynamic_image) => {
                    state.change_background_image(dynamic_image);
                }
                InputResult::ChangeShaderArt(shader_source) => {
                    state.change_shader_art(shader_source);
                }
                InputResult::ChangeFont(font_name) => {
                    state.change_font(font_name);
                }
                InputResult::ChangeAsciiOverrideFont(font_name) => {
                    state.change_ascii_override_font(font_name);
                }
                InputResult::ChangeEmojiStyle(style) => {
                    state.change_emoji_style(style);
                }
                InputResult::ToggleDecorations => {
                    window.set_decorations(!window.is_decorated());
                }
                InputResult::ChangeGlobalDirection(direction) => {
                    state.change_global_direction(direction);
                }
                InputResult::ChangeOutlineFillRule(outline_fill_rule) => {
                    state.change_outline_fill_rule(outline_fill_rule);
                }
                InputResult::ChangeWindowSize(window_size) => {
                    state.resize(window_size);
                }
                InputResult::ChangeQuarity(quarity) => state.change_quarity(quarity),
                InputResult::Noop => {}
            }
            if state.device_lost() {
                attributes.ensure_gpu(window);
                return;
            }
        }
        if let Some(data) = state.ime_request() {
            ime_update(window.as_ref().as_ref(), data, last_ime_request);
        } else if last_ime_request.is_none() {
            ime_update(
                window.as_ref().as_ref(),
                ime_request_data(state.context.window_size()),
                last_ime_request,
            );
        }
        record_start_of_phase("wait for next event");
    }
}

bitflags! {
    pub struct Flags: u32 {
        const FULL_SCREEN  = 0b_0000_0001;
        const EXIT_ON_ESC  = 0b_0000_0010;
        const TRANCEPARENT = 0b_0000_0100;
        const NO_TITLEBAR  = 0b_0000_1000;
        // focus が無い時に省エネモードにするかは選択可能にする
        const SLEEP_WHEN_FOCUS_LOST = 0b_0001_0000;
        const DEFAULT      = Self::EXIT_ON_ESC.bits() | Self::FULL_SCREEN.bits() | Self::SLEEP_WHEN_FOCUS_LOST.bits();
    }
}

pub struct SimpleStateSupport {
    pub window_icon: Option<Icon>,
    pub window_title: String,
    pub window_size: WindowSize,
    pub callback: Box<dyn SimpleStateCallback>,
    pub quarity: Quarity,
    pub color_theme: ColorTheme,
    pub flags: Flags,
    pub font_repository: FontRepository,
    pub performance_mode: bool,
    pub background_image: Option<DynamicImage>,
    pub shader_art: Option<String>,
}

pub async fn run_support(support: SimpleStateSupport) {
    cfg_if::cfg_if! {
        if #[cfg(target_arch = "wasm32")] {
            std::panic::set_hook(Box::new(console_error_panic_hook::hook));
            console_log::init_with_level(log::Level::Warn).expect("Could't initialize logger");
        } else {
            match env_logger::try_init() {
                Ok(_) => {},
                Err(_) => log::warn!("Logger is already initialized"),
            }
            use std::io::Write;
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                let mut file = std::fs::File::create("kashikishi.panic.log").expect("Could not create log file");
                writeln!(file, "{}", info).expect("Could not write to log file");
                default_hook(info);
            }));
        }
    }
    record_start_of_phase("initialize");

    let event_loop = EventLoop::new().unwrap();

    let _ = event_loop.run_app(Box::new(App {
        support: Some(support),
        window: None,
        attributes: None,
        #[cfg(target_arch = "wasm32")]
        state_sender_receiver: {
            use std::sync::mpsc::channel;
            channel()
        },
    }));
}

fn handle_action_result(input_result: InputResult, state: &mut RenderState) -> Option<InputResult> {
    match input_result {
        InputResult::ChangeColorTheme(color_theme) => {
            state.change_color_theme(color_theme);
            None
        }
        InputResult::ChangeBackgroundImage(dynamic_image) => {
            state.change_background_image(dynamic_image);
            None
        }
        InputResult::ChangeShaderArt(shader_source) => {
            state.change_shader_art(shader_source);
            None
        }
        InputResult::ChangeFont(font_name) => {
            state.change_font(font_name);
            None
        }
        InputResult::ChangeAsciiOverrideFont(font_name) => {
            state.change_ascii_override_font(font_name);
            None
        }
        InputResult::ChangeEmojiStyle(style) => {
            state.change_emoji_style(style);
            None
        }
        InputResult::ChangeGlobalDirection(direction) => {
            state.change_global_direction(direction);
            None
        }
        InputResult::ChangeOutlineFillRule(outline_fill_rule) => {
            state.change_outline_fill_rule(outline_fill_rule);
            None
        }
        InputResult::SendExit => Some(input_result),
        InputResult::ToggleFullScreen => Some(input_result),
        InputResult::SetFullScreen(_) => Some(input_result),
        InputResult::ToggleDecorations => Some(input_result),
        InputResult::ChangeWindowSize(_) => Some(input_result),
        InputResult::ChangeQuarity(_) => Some(input_result),
        InputResult::InputConsumed => None,
        InputResult::Noop => None,
    }
}

#[derive(PartialEq)]
pub enum InputResult {
    InputConsumed,
    ToggleFullScreen,
    SetFullScreen(bool),
    ToggleDecorations,
    ChangeColorTheme(ColorTheme),
    ChangeBackgroundImage(Option<DynamicImage>),
    ChangeShaderArt(Option<String>),
    ChangeGlobalDirection(Direction),
    ChangeOutlineFillRule(OutlineFillRule),
    ChangeWindowSize(WindowSize),
    ChangeFont(Option<String>),
    ChangeAsciiOverrideFont(Option<String>),
    ChangeEmojiStyle(EmojiStyle),
    ChangeQuarity(Quarity),
    SendExit,
    Noop,
}

pub trait SimpleStateCallback {
    fn init(&mut self, context: &UiContext);
    fn resize(&mut self, size: WindowSize);
    fn update(&mut self, context: &UiContext);
    fn input(&mut self, context: &UiContext, event: &WindowEvent) -> InputResult;
    fn action(&mut self, context: &UiContext, action: Action) -> InputResult;
    /// IME の候補ウィンドウ位置の計算に使う World を返す。
    /// None の場合はウィンドウ下部中央の既定位置を使う。
    fn world(&self) -> Option<&dyn layout_engine::World> {
        None
    }
    /// ポインタ移動を通知する World を返す。
    fn world_mut(&mut self) -> Option<&mut dyn layout_engine::World> {
        None
    }
    fn render(&'_ mut self) -> RenderData<'_>;
    fn initial_editor_settings(&self) -> EditorSettings {
        EditorSettings::default()
    }
    fn shutdown(&mut self, context: &UiContext);
    /// E2E テスト用に、現在の論理状態をテキストで返す
    fn snapshot_text(&self) -> Option<String> {
        None
    }
}

pub struct RenderData<'a> {
    pub camera: &'a Camera,
    pub model_batches: Vec<layout_engine::ModelRenderBatch<'a>>,
}

impl<'a> RenderData<'a> {
    pub fn from_batches(
        camera: &'a Camera,
        model_batches: Vec<layout_engine::ModelRenderBatch<'a>>,
    ) -> Self {
        Self {
            camera,
            model_batches,
        }
    }

    pub fn single_batch(
        camera: &'a Camera,
        glyph_instances: Vec<&'a GlyphInstances>,
        vector_instances: Vec<&'a VectorInstances<String>>,
        glyph_instances_for_modal: Vec<&'a GlyphInstances>,
        vector_instances_for_modal: Vec<&'a VectorInstances<String>>,
    ) -> Self {
        Self {
            camera,
            model_batches: vec![
                layout_engine::ModelRenderBatch {
                    surface_instances: vec![],
                    vector_instances,
                    glyph_instances,
                    opacity: 1.0,
                },
                layout_engine::ModelRenderBatch {
                    surface_instances: vec![],
                    vector_instances: vector_instances_for_modal,
                    glyph_instances: glyph_instances_for_modal,
                    opacity: 1.0,
                },
            ],
        }
    }
}

pub async fn generate_images<F>(
    support: SimpleStateSupport,
    num_of_frame: u32,
    frame_gain: Duration,
    mut callback: F,
) where
    F: FnMut(ImageBuffer<Rgba<u8>, Vec<u8>>, u32),
    F: Send,
{
    set_clock_mode(ClockMode::Fixed);

    let mut state = RenderState::new(
        RenderTargetRequest::Image {
            window_size: support.window_size,
        },
        support.quarity,
        support.color_theme,
        support.callback,
        support.font_repository,
        support.performance_mode,
        support.flags.contains(Flags::TRANCEPARENT),
        support.background_image,
        support.shader_art,
    )
    .await;
    state.resize(support.window_size);

    let mut frame = 0;
    loop {
        if frame >= num_of_frame {
            state.shutdown();
            break;
        }
        while let Ok(action) = state.action_queue_receiver.try_recv() {
            let _ = handle_action_result(state.action(action), &mut state);
        }

        state.update();
        let image = if let RenderTargetResponse::Image(image) = state.async_render().await.unwrap()
        {
            image
        } else {
            panic!("image is not found")
        };
        increment_fixed_clock(frame_gain);

        while let Ok(action) = state.post_action_queue_receiver.try_recv() {
            let _ = handle_action_result(state.action(action), &mut state);
        }

        callback(image, frame);
        frame += 1;
    }
}

pub async fn generate_image_iter(
    support: SimpleStateSupport,
    num_of_frame: u32,
    frame_gain: Duration,
) -> impl Iterator<Item = (ImageBuffer<Rgba<u8>, Vec<u8>>, u32)> {
    set_clock_mode(ClockMode::Fixed);

    let mut state = RenderState::new(
        RenderTargetRequest::Image {
            window_size: support.window_size,
        },
        support.quarity,
        support.color_theme,
        support.callback,
        support.font_repository,
        support.performance_mode,
        support.flags.contains(Flags::TRANCEPARENT),
        support.background_image,
        support.shader_art,
    )
    .await;
    state.resize(support.window_size);

    (0..num_of_frame).map(move |frame| {
        while let Ok(action) = state.action_queue_receiver.try_recv() {
            let _ = handle_action_result(state.action(action), &mut state);
        }

        state.update();
        let Ok(RenderTargetResponse::Image(image)) =
            futures::executor::block_on(async { state.async_render().await })
        else {
            panic!("image is not found")
        };
        increment_fixed_clock(frame_gain);

        while let Ok(action) = state.post_action_queue_receiver.try_recv() {
            let _ = handle_action_result(state.action(action), &mut state);
        }

        (image, frame)
    })
}

#[inline]
pub fn register_default_caret(context: &UiContext) {
    context.register_svg(
        caret_char(text_buffer::caret::CaretType::Primary).to_string(),
        include_str!("../asset/caret_primary.svg").to_string(),
    );
    context.register_svg(
        caret_char(text_buffer::caret::CaretType::Mark).to_string(),
        include_str!("../asset/caret_mark.svg").to_string(),
    );
}

#[inline]
pub fn register_default_border(context: &UiContext) {
    context.register_svg(
        BorderType::Horizontal.to_key(),
        include_str!("../asset/border_horizontal.svg").to_string(),
    );
    context.register_svg(
        BorderType::Vertical.to_key(),
        include_str!("../asset/border_vertical.svg").to_string(),
    );
    context.register_svg(
        BorderType::TopLeft.to_key(),
        include_str!("../asset/border_top_left.svg").to_string(),
    );
    context.register_svg(
        BorderType::TopRight.to_key(),
        include_str!("../asset/border_top_right.svg").to_string(),
    );
    context.register_svg(
        BorderType::BottomLeft.to_key(),
        include_str!("../asset/border_bottom_left.svg").to_string(),
    );
    context.register_svg(
        BorderType::BottomRight.to_key(),
        include_str!("../asset/border_bottom_right.svg").to_string(),
    );
}

/// UiSupport で利用する IME の機能はカーソル位置の通知のみ
#[inline]
fn ime_capabilities() -> ImeCapabilities {
    ImeCapabilities::default().with_cursor_area()
}

/// 入力先を持たないコールバック用に、従来の下部中央の配置を返す。
#[inline]
fn ime_request_data(window_size: WindowSize) -> ImeRequestData {
    // デフォルトではウィンドウの下部中央に配置する。IME や横書き前提なのでちょっと中央より左に寄せる
    ImeRequestData::default().with_cursor_area(
        PhysicalPosition::new(
            window_size.width as f64 / 4.0,
            window_size.height as f64 * 0.8,
        )
        .into(),
        PhysicalSize::new(0.0, window_size.height as f64 * 0.2).into(),
    )
}

#[inline]
fn ime_update(
    window: &dyn Window,
    data: ImeRequestData,
    last_request: &mut Option<ImeRequestData>,
) {
    if last_request.as_ref() == Some(&data) {
        return;
    }
    *last_request = Some(data.clone());
    if let Err(err) = window.request_ime_update(winit::window::ImeRequest::Update(data)) {
        log::warn!("Could not update IME: {err}");
    }
}
