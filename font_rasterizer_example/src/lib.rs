use font_collector::FontRepository;
use stroke_parser::Action;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
use web_time::Duration;

use font_rasterizer::{
    color_theme::ColorTheme,
    context::WindowSize,
    glyph_instances::GlyphInstances,
    morph::{MorphPairing, MorphTiming},
    motion::{EasingFuncType, MotionDetail, MotionFlags, MotionTarget, MotionType},
    rasterizer_pipeline::Quarity,
    time::now_millis,
    vector_instances::InstanceAttributes,
};
use glam::Quat;
use log::info;
use ui_support::ui_context::UiContext;
use ui_support::{
    Flags, InputResult, RenderData, SimpleStateCallback, SimpleStateSupport,
    camera::{Camera, CameraController},
    run_support,
};
use winit::event::{ButtonSource, ElementState, MouseButton, WindowEvent};

const FONT_DATA: &[u8] = include_bytes!("../../fonts/BIZUDMincho-Regular.ttf");
const EMOJI_FONT_DATA: &[u8] = include_bytes!("../../fonts/NotoEmoji-Regular.ttf");

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(start))]
pub async fn run() {
    let mut font_repository = FontRepository::default();
    font_repository.add_fallback_font_from_binary(FONT_DATA.to_vec(), None);
    font_repository.add_fallback_font_from_binary(EMOJI_FONT_DATA.to_vec(), None);

    let window_size = WindowSize::new(800, 600);
    let callback = SingleCharCallback::new(window_size);
    let support = SimpleStateSupport {
        window_icon: None,
        window_title: "Hello".to_string(),
        window_size,
        callback: Box::new(callback),
        quarity: Quarity::Middle,
        color_theme: ColorTheme::SolarizedDark,
        flags: Flags::DEFAULT,
        font_repository,
        performance_mode: false,
        background_image: None,
        shader_art: None,
    };
    run_support(support).await;
}

struct SingleCharCallback {
    camera: Camera,
    camera_controller: CameraController,
    glyphs: Vec<GlyphInstances>,
    motion: MyMotion,
    morph_index: usize,
}

/// 右クリックで順に切り替えるモーフィングの (変形前, 変形後, 対応付けの規則)。
const MORPHS: &[(char, char, MorphPairing)] = &[
    ('A', 'B', MorphPairing::Proportional),
    ('A', 'B', MorphPairing::TailPadding),
    ('1', '2', MorphPairing::Proportional),
    ('i', 'o', MorphPairing::Proportional),
    ('i', 'o', MorphPairing::TailPadding),
    ('あ', 'ア', MorphPairing::Proportional),
    ('あ', 'ア', MorphPairing::TailPadding),
    ('永', '炊', MorphPairing::Proportional),
    ('永', '炊', MorphPairing::TailPadding),
];

fn morph_glyphs(context: &UiContext, index: usize) -> GlyphInstances {
    let (from, to, pairing) = MORPHS[index];
    info!("morph:{from} -> {to} ({pairing:?})");
    let mut instance = GlyphInstances::new_morph(from, to, context.device());
    // 往復を繰り返して変形の途中を観察しやすくする
    let easing = MotionFlags::builder()
        .motion_type(MotionType::EaseInOut(EasingFuncType::Cubic, true))
        .motion_detail(MotionDetail::TURN_BACK)
        .build();
    instance.push(InstanceAttributes {
        position: (1.5, 0.0, 0.0).into(),
        color: context.color_theme().yellow().get_color(),
        morph: Some(
            MorphTiming::new(easing, now_millis(), Duration::from_millis(3000))
                .with_pairing(pairing),
        ),
        ..Default::default()
    });
    context.register_string([from, to].into_iter().collect());
    instance
}

#[derive(Debug)]
enum MyMotion {
    None,
    WaveX,
    WaveY,
}

impl MyMotion {
    fn next(&self) -> Self {
        match self {
            Self::None => Self::WaveX,
            Self::WaveX => Self::WaveY,
            Self::WaveY => Self::None,
        }
    }
    fn motion_flags(&self) -> MotionFlags {
        match self {
            Self::None => MotionFlags::ZERO_MOTION,
            Self::WaveX => MotionFlags::builder()
                .motion_type(MotionType::EaseOut(EasingFuncType::Sin, false))
                .motion_target(MotionTarget::ROTATE_Z_PLUS)
                .build(),
            Self::WaveY => MotionFlags::builder()
                .motion_type(MotionType::EaseOut(EasingFuncType::Sin, false))
                .motion_detail(MotionDetail::USE_XY_DISTANCE)
                .motion_target(MotionTarget::ROTATE_Z_MINUS)
                .build(),
        }
    }
}

impl SingleCharCallback {
    fn new(window_size: WindowSize) -> Self {
        Self {
            camera: Camera::basic(window_size),
            camera_controller: CameraController::new(10.0),
            glyphs: Vec::new(),
            motion: MyMotion::None,
            morph_index: 0,
        }
    }
}

impl SimpleStateCallback for SingleCharCallback {
    fn init(&mut self, context: &UiContext) {
        let value = InstanceAttributes {
            color: context.color_theme().cyan().get_color(),
            motion: self.motion.motion_flags(),
            gain: 2.0,
            duration: Duration::from_millis(1000),
            ..Default::default()
        };
        let mut instance = GlyphInstances::new('あ', context.device());
        instance.push(value);
        self.glyphs.push(instance);
        let chars = vec!['あ'].into_iter().collect();
        context.register_string(chars);
        self.glyphs.push(morph_glyphs(context, self.morph_index));
    }

    fn update(&mut self, context: &UiContext) {
        self.glyphs
            .iter_mut()
            .for_each(|i| i.update_buffer(context.device(), context.queue()));
    }

    fn input(&mut self, context: &UiContext, event: &WindowEvent) -> InputResult {
        match event {
            WindowEvent::PointerButton {
                state: ElementState::Pressed,
                button: ButtonSource::Mouse(MouseButton::Right),
                ..
            } => {
                self.morph_index = (self.morph_index + 1) % MORPHS.len();
                self.glyphs.retain(|i| i.morph_from.is_none());
                self.glyphs.push(morph_glyphs(context, self.morph_index));
                InputResult::InputConsumed
            }
            WindowEvent::PointerButton {
                state: ElementState::Pressed,
                button: ButtonSource::Mouse(MouseButton::Left),
                ..
            } => {
                self.motion = self.motion.next();
                info!("next motion:{:?}", self.motion);
                self.glyphs.iter_mut().for_each(|i| {
                    if i.c == 'あ' {
                        i.clear();
                        i.push(InstanceAttributes::new(
                            (0.0, 0.0, 0.0).into(),
                            Quat::IDENTITY,
                            [1.0, 1.0],
                            [1.0, 1.0],
                            ColorTheme::SolarizedDark.cyan().get_color(),
                            self.motion.motion_flags(),
                            now_millis(),
                            2.0,
                            Duration::from_millis(1000),
                        ))
                    }
                });
                InputResult::InputConsumed
            }
            _ => InputResult::Noop,
        }
    }

    fn action(&mut self, _context: &UiContext, _action: Action) -> InputResult {
        InputResult::Noop
    }

    fn resize(&mut self, size: WindowSize) {
        self.camera_controller
            .update_camera_aspect(&mut self.camera, size);
    }

    fn render(&'_ mut self) -> RenderData<'_> {
        RenderData::single_batch(
            &self.camera,
            self.glyphs.iter().collect(),
            vec![],
            vec![],
            vec![],
        )
    }

    fn shutdown(&mut self, _context: &UiContext) {}
}
