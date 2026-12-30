mod svg_frames;

use std::collections::HashSet;

use font_collector::FontRepository;
use font_rasterizer::{
    color_theme::ColorTheme,
    context::WindowSize,
    morph::{MorphPairing, MorphTiming},
    motion::{EasingFuncType, MotionFlags, MotionType},
    rasterizer_pipeline::Quarity,
    time::now_millis,
    vector_instances::{InstanceAttributes, VectorInstances},
};
use glam::{Vec2, Vec3};
use stroke_parser::Action;
use ui_support::{
    Flags, InputResult, RenderData, SimpleStateCallback, SimpleStateSupport,
    camera::{Camera, CameraController},
    run_support,
    ui_context::UiContext,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
use web_time::{Duration, Instant};
use winit::{
    event::{ElementState, KeyEvent, WindowEvent},
    keyboard::{Key, NamedKey},
};

const MOVE_SPEED: f32 = 0.42;
const CHARACTER_SCALE: f32 = 0.62;
const STEP_DURATION: Duration = Duration::from_millis(240);

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(start))]
pub async fn run() {
    let window_size = WindowSize::new(1024, 768);
    let support = SimpleStateSupport {
        window_icon: None,
        window_title: "SVG Morphing Character".to_string(),
        window_size,
        callback: Box::new(CharacterDemo::new(window_size)),
        quarity: Quarity::High,
        color_theme: ColorTheme::WarmLight,
        flags: Flags::DEFAULT,
        font_repository: FontRepository::default(),
        performance_mode: false,
        background_image: None,
        shader_art: None,
    };
    run_support(support).await;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Arrow {
    Up,
    Down,
    Left,
    Right,
}

impl Arrow {
    fn from_key(key: &Key) -> Option<Self> {
        match key {
            Key::Named(NamedKey::ArrowUp) => Some(Self::Up),
            Key::Named(NamedKey::ArrowDown) => Some(Self::Down),
            Key::Named(NamedKey::ArrowLeft) => Some(Self::Left),
            Key::Named(NamedKey::ArrowRight) => Some(Self::Right),
            _ => None,
        }
    }

    fn facing(self) -> (svg_frames::Facing, f32) {
        match self {
            Self::Up => (svg_frames::Facing::Back, 1.0),
            Self::Down => (svg_frames::Facing::Front, 1.0),
            Self::Left => (svg_frames::Facing::Side, -1.0),
            Self::Right => (svg_frames::Facing::Side, 1.0),
        }
    }

    fn vector(self) -> Vec2 {
        match self {
            Self::Up => Vec2::Y,
            Self::Down => -Vec2::Y,
            Self::Left => -Vec2::X,
            Self::Right => Vec2::X,
        }
    }
}

struct CharacterDemo {
    camera: Camera,
    camera_controller: CameraController,
    window_size: WindowSize,
    character: Option<VectorInstances<String>>,
    current_frame: &'static svg_frames::Frame,
    horizontal_scale: f32,
    position: Vec2,
    pressed: HashSet<Arrow>,
    step: svg_frames::Step,
    step_elapsed: Duration,
    last_update: Instant,
}

impl CharacterDemo {
    fn new(window_size: WindowSize) -> Self {
        let mut camera = Camera::basic(window_size);
        let mut controller = CameraController::new(0.0);
        controller.update_camera(&mut camera);
        controller.reset_state();

        Self {
            camera,
            camera_controller: controller,
            window_size,
            character: None,
            current_frame: svg_frames::find(svg_frames::Facing::Front, svg_frames::Step::Left),
            horizontal_scale: 1.0,
            position: Vec2::ZERO,
            pressed: HashSet::new(),
            step: svg_frames::Step::Left,
            step_elapsed: Duration::ZERO,
            last_update: Instant::now(),
        }
    }

    fn active_arrow(&self) -> Option<Arrow> {
        [Arrow::Up, Arrow::Down, Arrow::Left, Arrow::Right]
            .into_iter()
            .find(|arrow| self.pressed.contains(arrow))
    }

    fn replace_frame(&mut self, context: &UiContext, facing: svg_frames::Facing, scale: f32) {
        self.step = match self.step {
            svg_frames::Step::Left => svg_frames::Step::Right,
            svg_frames::Step::Right => svg_frames::Step::Left,
        };
        let next = svg_frames::find(facing, self.step);
        let easing = MotionFlags::builder()
            .motion_type(MotionType::EaseInOut(EasingFuncType::Cubic, false))
            .build();
        let mut character = VectorInstances::new_morph(
            self.current_frame.key.into(),
            next.key.into(),
            context.device(),
        );
        character.push(InstanceAttributes {
            position: (self.position.x, self.position.y, 0.0).into(),
            instance_scale: [CHARACTER_SCALE * scale, CHARACTER_SCALE],
            color: context.color_theme().text_emphasized().get_color(),
            morph: Some(
                MorphTiming::new(easing, now_millis(), STEP_DURATION)
                    .with_pairing(MorphPairing::Proportional),
            ),
            ..Default::default()
        });
        character.update_buffer(context.device(), context.queue());
        self.character = Some(character);
        self.current_frame = next;
        self.horizontal_scale = scale;
    }

    fn start_walking(&mut self, context: &UiContext, arrow: Arrow) {
        let (facing, scale) = arrow.facing();
        self.step_elapsed = Duration::ZERO;
        self.replace_frame(context, facing, scale);
    }

    fn movement_vector(&self) -> Vec2 {
        self.pressed
            .iter()
            .fold(Vec2::ZERO, |sum, arrow| sum + arrow.vector())
            .try_normalize()
            .unwrap_or(Vec2::ZERO)
    }

    fn clamp_position(&mut self) {
        let x_limit = self.window_size.aspect() * 0.34;
        self.position.x = self.position.x.clamp(-x_limit, x_limit);
        self.position.y = self.position.y.clamp(-0.28, 0.28);
    }
}

impl SimpleStateCallback for CharacterDemo {
    fn init(&mut self, context: &UiContext) {
        for frame in svg_frames::all() {
            context.register_svg(frame.key.into(), frame.svg.into());
        }

        let mut character = VectorInstances::new(self.current_frame.key.into(), context.device());
        character.push(InstanceAttributes {
            position: Vec3::ZERO,
            instance_scale: [CHARACTER_SCALE, CHARACTER_SCALE],
            color: context.color_theme().text_emphasized().get_color(),
            ..Default::default()
        });
        character.update_buffer(context.device(), context.queue());
        self.character = Some(character);
    }

    fn update(&mut self, context: &UiContext) {
        let now = Instant::now();
        let dt = (now - self.last_update).min(Duration::from_millis(50));
        self.last_update = now;

        let movement = self.movement_vector();
        if movement != Vec2::ZERO {
            self.position += movement * MOVE_SPEED * dt.as_secs_f32();
            self.clamp_position();
            self.step_elapsed += dt;
            if self.step_elapsed >= STEP_DURATION
                && let Some(arrow) = self.active_arrow()
            {
                let (facing, scale) = arrow.facing();
                self.step_elapsed -= STEP_DURATION;
                self.replace_frame(context, facing, scale);
            }
        }

        if let Some(character) = self.character.as_mut()
            && let Some(instance) = character.get_mut(
                &font_rasterizer::vector_instances::InstanceKey::Monotonic(0),
            )
        {
            instance.position = (self.position.x, self.position.y, 0.0).into();
            instance.instance_scale = [CHARACTER_SCALE * self.horizontal_scale, CHARACTER_SCALE];
            character.update_buffer(context.device(), context.queue());
        }
    }

    fn input(&mut self, context: &UiContext, event: &WindowEvent) -> InputResult {
        if matches!(event, WindowEvent::Focused(false)) {
            self.pressed.clear();
            return InputResult::InputConsumed;
        }

        let WindowEvent::KeyboardInput {
            event: KeyEvent {
                state, logical_key, ..
            },
            ..
        } = event
        else {
            return InputResult::Noop;
        };
        let Some(arrow) = Arrow::from_key(logical_key) else {
            return InputResult::Noop;
        };

        match state {
            ElementState::Pressed => {
                if self.pressed.insert(arrow) {
                    self.start_walking(context, arrow);
                }
            }
            ElementState::Released => {
                self.pressed.remove(&arrow);
            }
        }
        InputResult::InputConsumed
    }

    fn action(&mut self, _context: &UiContext, _action: Action) -> InputResult {
        InputResult::Noop
    }

    fn resize(&mut self, size: WindowSize) {
        self.window_size = size;
        self.camera_controller
            .update_camera_aspect(&mut self.camera, size);
    }

    fn render(&'_ mut self) -> RenderData<'_> {
        let vectors = self.character.iter().collect();
        RenderData::single_batch(&self.camera, vec![], vectors, vec![], vec![])
    }

    fn shutdown(&mut self, _context: &UiContext) {}
}
