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
const COLOR_EMOJI_FONT_DATA: &[u8] = include_bytes!("../../fonts/NotoColorEmoji-COLRv1.ttf");

fn font_repository() -> FontRepository {
    let mut font_repository = FontRepository::default();
    font_repository.add_fallback_font_from_binary(FONT_DATA.to_vec(), None);
    font_repository.add_fallback_font_from_binary(COLOR_EMOJI_FONT_DATA.to_vec(), None);
    font_repository.add_fallback_font_from_binary(EMOJI_FONT_DATA.to_vec(), None);
    font_repository
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(start))]
pub async fn run() {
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
        font_repository: font_repository(),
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
    ('1', '2', MorphPairing::Proportional),
    ('i', 'o', MorphPairing::Proportional),
    ('あ', 'ア', MorphPairing::Proportional),
    ('永', '炊', MorphPairing::Proportional),
    ('A', 'B', MorphPairing::TailPadding),
    ('i', 'o', MorphPairing::TailPadding),
    ('あ', 'ア', MorphPairing::TailPadding),
    ('永', '炊', MorphPairing::TailPadding),
    // 絵文字 → 絵文字
    ('🐖', '🔥', MorphPairing::Proportional),
    ('🍎', '⭐', MorphPairing::TailPadding),
    ('🌞', '🌙', MorphPairing::Proportional),
    ('🍄', '🌸', MorphPairing::TailPadding),
    ('🐟', '🚀', MorphPairing::Proportional),
    // 文字 → 絵文字
    ('A', '🚀', MorphPairing::Proportional),
    ('火', '🔥', MorphPairing::TailPadding),
    ('家', '🏠', MorphPairing::Proportional),
    ('花', '🌸', MorphPairing::TailPadding),
    // 絵文字 → 文字
    ('🐖', '豚', MorphPairing::Proportional),
    ('🔥', '火', MorphPairing::TailPadding),
    ('🌙', '月', MorphPairing::Proportional),
    ('🐟', '魚', MorphPairing::TailPadding),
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
        position: (0.25, 0.0, 0.0).into(),
        instance_scale: [0.45, 0.45],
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
            position: (-0.25, 0.0, 0.0).into(),
            instance_scale: [0.45, 0.45],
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
                            (-0.25, 0.0, 0.0).into(),
                            Quat::IDENTITY,
                            [1.0, 1.0],
                            [0.45, 0.45],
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::{collections::BTreeMap, sync::Arc};

    use font_collector::FontCollector;
    use font_rasterizer::{
        char_width_calcurator::CharWidth, font_converter::convert_char_to_vector_vertices,
    };

    use super::*;
    use ui_support::{
        action_recorder::snapshot_action,
        headless::{HeadlessOptions, run_headless},
    };

    #[test]
    fn every_demo_morph_pair_has_glyph_outlines() {
        let collector = FontCollector::default();
        let fonts = vec![
            collector.convert_font(FONT_DATA.to_vec(), None).unwrap(),
            collector
                .convert_font(COLOR_EMOJI_FONT_DATA.to_vec(), None)
                .unwrap(),
            collector
                .convert_font(EMOJI_FONT_DATA.to_vec(), None)
                .unwrap(),
        ];
        let fonts = Arc::new(fonts);
        for &(from, to, _) in MORPHS {
            for character in [from, to] {
                let (horizontal, _) = convert_char_to_vector_vertices(
                    fonts.clone(),
                    None,
                    character,
                    CharWidth::Wide,
                )
                .unwrap_or_else(|error| {
                    panic!("failed to convert demo morph character {character}: {error}")
                });
                assert!(
                    !horizontal.curves().is_empty(),
                    "demo morph character {character} has no outline"
                );
            }
        }
    }

    struct MorphSnapshotCallback {
        inner: SingleCharCallback,
        updates: u32,
    }

    impl SimpleStateCallback for MorphSnapshotCallback {
        fn init(&mut self, context: &UiContext) {
            self.inner.init(context);
            context.register_action(snapshot_action("start"));
        }

        fn resize(&mut self, size: WindowSize) {
            self.inner.resize(size);
        }

        fn update(&mut self, context: &UiContext) {
            self.inner.update(context);
            self.updates += 1;
            let snapshot = match self.updates {
                8 => Some("middle"),
                15 => Some("end"),
                _ => None,
            };
            if let Some(name) = snapshot {
                context.register_action(snapshot_action(name));
            }
            if self.updates == 17 {
                self.inner
                    .glyphs
                    .retain(|glyphs| glyphs.morph_from.is_none());
                let (_, target_char, _) = MORPHS[self.inner.morph_index];
                let mut target = GlyphInstances::new(target_char, context.device());
                target.push(InstanceAttributes {
                    position: (0.25, 0.0, 0.0).into(),
                    instance_scale: [0.45, 0.45],
                    color: context.color_theme().yellow().get_color(),
                    ..Default::default()
                });
                self.inner.glyphs.push(target);
                context.register_action(snapshot_action("normal-end"));
            }
        }

        fn input(&mut self, context: &UiContext, event: &WindowEvent) -> InputResult {
            self.inner.input(context, event)
        }

        fn action(&mut self, context: &UiContext, action: Action) -> InputResult {
            self.inner.action(context, action)
        }

        fn render(&'_ mut self) -> RenderData<'_> {
            self.inner.render()
        }

        fn shutdown(&mut self, context: &UiContext) {
            self.inner.shutdown(context);
        }
    }

    fn morph_snapshots(morph_index: usize) -> BTreeMap<String, Vec<u8>> {
        let _ = env_logger::builder().is_test(true).try_init();
        let window_size = WindowSize::new(800, 600);
        let mut callback = SingleCharCallback::new(window_size);
        callback.morph_index = morph_index;
        let support = SimpleStateSupport {
            window_icon: None,
            window_title: "Morph test".to_string(),
            window_size,
            callback: Box::new(MorphSnapshotCallback {
                inner: callback,
                updates: 0,
            }),
            quarity: Quarity::Middle,
            color_theme: ColorTheme::SolarizedDark,
            flags: Flags::DEFAULT,
            font_repository: font_repository(),
            performance_mode: false,
            background_image: None,
            shader_art: None,
        };
        let mut snapshots = BTreeMap::new();

        pollster::block_on(run_headless(
            support,
            HeadlessOptions {
                frame_gain: Duration::from_millis(100),
                max_frames: 18,
            },
            |snapshot| {
                snapshots.insert(snapshot.name, snapshot.image.into_raw());
            },
        ));
        snapshots
    }

    fn assert_morph_changes_rendered_pixels(snapshots: BTreeMap<String, Vec<u8>>) {
        let start = snapshots.get("start").expect("start snapshot");
        let middle = snapshots.get("middle").expect("middle snapshot");
        let end = snapshots.get("end").expect("end snapshot");
        let normal_end = snapshots.get("normal-end").expect("normal-end snapshot");
        let changed_pixels = |left: &[u8], right: &[u8]| {
            let (left_pixels, left_remainder) = left.as_chunks::<4>();
            let (right_pixels, right_remainder) = right.as_chunks::<4>();
            assert!(left_remainder.is_empty() && right_remainder.is_empty());
            left_pixels
                .iter()
                .zip(right_pixels)
                .filter(|(left, right)| left != right)
                .count()
        };
        assert!(
            changed_pixels(start, middle) > 0,
            "the morph did not change between t=0 and t=800ms"
        );
        assert!(
            changed_pixels(middle, end) > 0,
            "the morph did not change between t=800ms and t=1500ms"
        );
        let maximum_difference = end
            .iter()
            .zip(normal_end)
            .map(|(left, right)| left.abs_diff(*right))
            .max()
            .unwrap_or(0);
        assert!(
            maximum_difference <= 1,
            "the morphed endpoint differs from the normal target glyph: {maximum_difference}"
        );
    }

    #[test]
    #[ignore = "requires a WebGPU adapter"]
    fn headless_morph_changes_rendered_pixels() {
        assert_morph_changes_rendered_pixels(morph_snapshots(0));
    }

    #[test]
    #[ignore = "requires a WebGPU adapter"]
    fn headless_color_morph_changes_rendered_pixels() {
        let index = MORPHS
            .iter()
            .position(|&(from, to, _)| (from, to) == ('🐖', '🔥'))
            .expect("emoji-to-emoji morph");
        assert_morph_changes_rendered_pixels(morph_snapshots(index));
    }

    #[test]
    #[ignore = "requires a WebGPU adapter"]
    fn headless_text_to_color_morph_changes_rendered_pixels() {
        let index = MORPHS
            .iter()
            .position(|&(from, to, _)| (from, to) == ('A', '🚀'))
            .expect("text-to-emoji morph");
        assert_morph_changes_rendered_pixels(morph_snapshots(index));
    }

    #[test]
    #[ignore = "requires a WebGPU adapter"]
    fn headless_color_to_text_morph_changes_rendered_pixels() {
        let index = MORPHS
            .iter()
            .position(|&(from, to, _)| (from, to) == ('🐟', '魚'))
            .expect("emoji-to-text morph");
        assert_morph_changes_rendered_pixels(morph_snapshots(index));
    }
}
