#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
/* ↑は Windows で実行する時にコマンドプロンプトが開かないようにするためのもの。 */
mod action_repository;
#[allow(dead_code)]
mod categorized_memos;
mod editor_controls;
mod kashikishi_actions;
mod kashikishi_config;
mod local_datetime_format;
mod memos;
mod paths;
mod rokid_max_ext;
mod scenario_test;
mod single_instance;
mod snapshot_text;
mod system_info_card;
mod world;

use std::{
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Mutex,
};

use arboard::Clipboard;
use clap::{Parser, Subcommand};
use font_collector::{EmojiStyle, FontCollector, FontRepository};
use rokid_max_ext::RokidMaxAction;
use stroke_parser::{
    Action, ActionArgument, ActionStore, CommandName, CommandNamespace,
    action_store_parser::parse_setting,
};
use text_buffer::action::EditorOperation;
use winit::{event::WindowEvent, icon::RgbaIcon};
use world::{
    CategorizedMemosWorld, HelpWorld, ModalWorld, NullWorld, StartWorld, TagbaseMemosWorld,
};

use font_rasterizer::{context::WindowSize, rasterizer_pipeline::Quarity, time::set_clock_mode};
use log::info;
use ui_support::{
    FadeOut, Flags, InputResult, RenderData, SimpleStateCallback, SimpleStateSupport,
    action::{ActionProcessor, ActionProcessorStore},
    action_recorder::{
        ActionRecordRepository, ActionRecorder, FileActionRecordRepository,
        InMemoryActionRecordRepository,
    },
    camera::{CameraAdjustment, CameraOperation},
    layout_engine::{Model, ModelOperation, World},
    register_default_border, register_default_caret, run_support,
    ui::{caret_char, ime_chars},
    ui_context::UiContext,
};

use crate::{
    kashikishi_actions::command_palette_select, kashikishi_config::KashikishiConfig,
    system_info_card::SystemInfoCard, world::MarkdownPresentationWorld,
};

const ICON_IMAGE: &[u8] = include_bytes!("../kashikishi-icon.ico");

const FONT_DATA: &[u8] = include_bytes!("../../fonts/BIZUDMincho-Regular.ttf");
const EMOJI_FONT_DATA: &[u8] = include_bytes!("../../fonts/NotoEmoji-Regular.ttf");
const COLOR_EMOJI_FONT_DATA: &[u8] = include_bytes!("../../fonts/NotoColorEmoji-COLRv1.ttf");
const LOG_FILE_NAME: &str = "kashikishi.log";
const LOG_GENERATIONS: usize = 5;

pub fn main() -> std::process::ExitCode {
    //std::env::set_var("RUST_LOG", "simple_text=debug");
    //std::env::set_var("RUST_LOG", "font_rasterizer::ui::textedit=info");
    //std::env::set_var("RUST_LOG", "font_rasterizer::ui::view_element_state=debug");
    //std::env::set_var("RUST_LOG", "font_rasterizer::layout_engine=info");
    //std::env::set_var("RUST_LOG", "ui_support::action::system=debug");
    //std::env::set_var("FONT_RASTERIZER_DEBUG", "debug");
    let args = Args::parse();
    // 起動中の炊紙のログをローテートしないよう、ロガーの初期化より前に判定する。
    // test サブコマンドは一時ディレクトリで動くため対象外。
    let (_instance_lock, instance_lock_error) = if matches!(args.command, Some(Command::Test(_))) {
        (None, None)
    } else {
        match single_instance::acquire() {
            Ok(lock) => (Some(lock), None),
            Err(err @ single_instance::SingleInstanceError::AlreadyRunning { .. }) => {
                eprintln!("{err}");
                return std::process::ExitCode::SUCCESS;
            }
            Err(err) => (None, Some(err)),
        }
    };
    if let Err(err) = init_rotating_file_logger() {
        eprintln!("failed to initialize file logger: {err}");
    }
    if let Some(err) = instance_lock_error {
        log::warn!("{err}; starting without the single-instance check");
    }
    if let Some(Command::Test(test_args)) = args.command.clone() {
        warn_ignored_options_for_test(&args);
        return scenario_test::run_test(*test_args);
    }
    pollster::block_on(run(args));
    std::process::ExitCode::SUCCESS
}

/// test サブコマンドでは環境を固定するため、通常起動用のオプションは使わない
fn warn_ignored_options_for_test(args: &Args) {
    let defaults = Args::parse_from(["kashikishi"]);
    if args.performance_mode
        || args.use_embedded_font
        || args.clear_glyph_cache
        || args.font_names != defaults.font_names
    {
        let message = "options before `test` are ignored in test mode";
        eprintln!("warning: {message}");
        log::warn!("{message}");
    }
}

fn init_rotating_file_logger() -> io::Result<()> {
    let log_dir = resolve_log_dir();
    fs::create_dir_all(&log_dir)?;
    rotate_log_files(&log_dir, LOG_FILE_NAME, LOG_GENERATIONS)?;

    let log_path = log_dir.join(LOG_FILE_NAME);
    let log_file = fs::File::create(&log_path)?;

    let mut builder = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,ui_support::render_state=info"),
    );
    builder
        .format_timestamp_millis()
        .target(env_logger::Target::Pipe(Box::new(log_file)))
        .try_init()
        .map_err(|err| io::Error::other(err.to_string()))?;

    Ok(())
}

fn resolve_log_dir() -> PathBuf {
    match dirs::data_local_dir() {
        Some(dir) => dir.join("kashikishi").join("logs"),
        None => PathBuf::from(".").join("logs"),
    }
}

fn rotate_log_files(log_dir: &Path, base_name: &str, generations: usize) -> io::Result<()> {
    if generations == 0 {
        return Ok(());
    }

    let oldest = log_dir.join(format!("{base_name}.{generations}"));
    if oldest.exists() {
        fs::remove_file(&oldest)?;
    }

    for i in (1..generations).rev() {
        let src = log_dir.join(format!("{base_name}.{i}"));
        let dst = log_dir.join(format!("{base_name}.{}", i + 1));
        if src.exists() {
            fs::rename(src, dst)?;
        }
    }

    let current = log_dir.join(base_name);
    if current.exists() {
        fs::rename(current, log_dir.join(format!("{base_name}.1")))?;
    }

    Ok(())
}

#[derive(Parser, Debug, Clone)]
#[command(author, version, about = "idea note", long_about = None)]
pub struct Args {
    /// use high performance mode
    #[arg(short, long, default_value = "false")]
    pub performance_mode: bool,

    /// use embedded font
    #[arg(short, long, default_value = "false")]
    pub use_embedded_font: bool,

    /// font
    #[arg(short, long, default_values = ["UD デジタル 教科書体 N", "UD デジタル 教科書体 N-R"])]
    pub font_names: Vec<String>,

    /// clear glyph cache before startup
    #[arg(long, default_value = "false")]
    pub clear_glyph_cache: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug, Clone)]
pub enum Command {
    /// record operations and save them to a file (JSON Lines) on action-recorder:stop-record
    Record {
        /// output file of the recorded actions
        path: PathBuf,
    },
    /// replay a scenario without a window and save snapshots (for E2E tests)
    Test(Box<scenario_test::TestArgs>),
}

struct SystemCommandPalette;
impl ActionProcessor for SystemCommandPalette {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "command-palette".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let narrow = match arg {
            ActionArgument::String(value) => Some(value.to_owned()),
            _ => None,
        };
        let modal = command_palette_select(context, narrow);
        context.register_string(modal.to_string());
        world.add_modal(Box::new(modal));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);
        InputResult::InputConsumed
    }
}

/// 白黒とカラーの絵文字フォントを両方登録し、設定に応じた方を使う。
fn add_emoji_fonts(font_repository: &mut FontRepository, color_emoji: bool) {
    font_repository.set_emoji_font_from_binary(EmojiStyle::Monochrome, EMOJI_FONT_DATA.to_vec());
    font_repository.set_emoji_font_from_binary(EmojiStyle::Color, COLOR_EMOJI_FONT_DATA.to_vec());
    font_repository.set_emoji_style(if color_emoji {
        EmojiStyle::Color
    } else {
        EmojiStyle::Monochrome
    });
}

pub async fn run(args: Args) {
    // clear glyph cache if requested
    if args.clear_glyph_cache {
        font_rasterizer::clear_glyph_cache();
    }

    // load config
    let config = KashikishiConfig::load();

    // setup icon
    let icon_image = image::load_from_memory(ICON_IMAGE).unwrap().to_rgba8();
    let icon = RgbaIcon::new(icon_image.to_vec(), icon_image.width(), icon_image.height())
        .ok()
        .map(|icon| icon.into());

    // setup font
    let font_repository = {
        let mut font_collector = FontCollector::default();
        if !args.use_embedded_font {
            font_collector.add_system_fonts();
            if let Some(cache_dir) = dirs::cache_dir() {
                font_collector
                    .set_name_cache_file(cache_dir.join("kashikishi").join("font_names.json"));
            }
        }
        let mut font_repository = FontRepository::new(font_collector);
        if !args.use_embedded_font {
            args.font_names.iter().for_each(|name| {
                font_repository.add_fallback_font_from_system(name);
            });
        }

        // 埋め込みフォントを追加
        font_repository.add_fallback_font_from_binary(FONT_DATA.to_vec(), None);
        add_emoji_fonts(&mut font_repository, config.color_emoji);

        // コンフィグで指定されたフォントを優先的に設定する
        if let Some(font_name) = &config.font {
            font_repository.set_primary_font(font_name);
        }
        if let Some(ascii_override_font) = &config.ascii_override_font {
            font_repository.set_ascii_override_font(ascii_override_font);
        }
        font_repository
    };

    set_clock_mode(font_rasterizer::time::ClockMode::StepByStep);
    let window_size = WindowSize::new(800, 600);

    // 設定ファイルで指定された組み込みシェーダーアートを読み込む
    let shader_art = config.background_shader.as_deref().and_then(|name| {
        match font_rasterizer::builtin_shader_art::find_by_name(name) {
            Some(source) => Some(source.to_string()),
            None => {
                log::warn!("組み込みシェーダー '{}' が見つかりません", name);
                None
            }
        }
    });

    let color_theme = config.editor_settings.color_theme();
    let record_repository: Box<dyn ActionRecordRepository> = match &args.command {
        Some(Command::Record { path }) => Box::new(FileActionRecordRepository::new(path)),
        _ => Box::new(InMemoryActionRecordRepository::default()),
    };
    let callback = KashikishiCallback::new(
        window_size,
        config,
        ActionRecorder::new(record_repository),
        false,
    );
    let support = SimpleStateSupport {
        window_icon: icon,
        window_title: "Kashikishi".to_string(),
        window_size,
        callback: Box::new(callback),
        //quarity: Quarity::CappedVeryHigh(1920 * 2, 1200 * 2),
        quarity: Quarity::Middle,
        color_theme,
        flags: Flags::DEFAULT,
        font_repository,
        performance_mode: args.performance_mode,
        background_image: None,
        shader_art,
    };
    run_support(support).await;
}

struct OutgoingWorld {
    world: Box<dyn ModalWorld>,
    fade: FadeOut,
}

// モード切替で前のワールドがフェードアウトする長さ
const WORLD_EXIT_DURATION: web_time::Duration = web_time::Duration::from_millis(500);

struct KashikishiCallback {
    store: ActionStore,
    world: Box<dyn ModalWorld>,
    // モード切替で退場中のワールド。フェードアウトが終わるまで現在のワールドの奥に描画する
    outgoing_worlds: Vec<OutgoingWorld>,
    /// スナップショットのテキストに出力するワールドの識別名
    world_name: &'static str,
    action_processor_store: ActionProcessorStore,
    rokid_max_action: Rc<Mutex<RokidMaxAction>>,
    action_recorder: Rc<Mutex<ActionRecorder>>,
    config: KashikishiConfig,
    // init で UiContext が渡されるまでは作れない。表示しない設定のときは None のまま
    system_info_card: Option<SystemInfoCard>,
    show_system_info: bool,
    // システム情報カードと World ごとの情報カードをまとめて表示するかどうか
    info_panel_visible: bool,
    editor_controls: editor_controls::EditorControls,
}

impl KashikishiCallback {
    fn new(
        window_size: WindowSize,
        config: KashikishiConfig,
        action_recorder: ActionRecorder,
        show_system_info: bool,
    ) -> Self {
        let mut store: ActionStore = Default::default();
        let key_setting = include_str!("../asset/key-settings.txt");
        info!("{}", key_setting);
        let keybinds = parse_setting(key_setting);
        keybinds
            .iter()
            .for_each(|k| store.register_keybind(k.clone()));

        let mut action_processor_store = ActionProcessorStore::default();
        action_processor_store.add_default_system_processors();
        action_processor_store.add_default_edit_processors();
        action_processor_store.add_default_world_processors();
        action_processor_store.add_processor(Box::new(SystemCommandPalette));

        let action_recorder = Rc::new(Mutex::new(action_recorder));
        action_processor_store.add_namespace_processors(action_recorder.clone());

        let rokid_max_action = RokidMaxAction::new();
        let rokid_max_action = Rc::new(Mutex::new(rokid_max_action));
        action_processor_store.add_namespace_processors(rokid_max_action.clone());

        Self {
            store,
            world: Box::new(NullWorld::new(window_size)),
            outgoing_worlds: Vec::new(),
            world_name: "null",
            action_processor_store,
            rokid_max_action,
            action_recorder,
            config,
            system_info_card: None,
            show_system_info,
            info_panel_visible: true,
            editor_controls: editor_controls::EditorControls::default(),
        }
    }

    fn execute_world_action(
        &mut self,
        command_name: &str,
        _argument: ActionArgument,
        context: &UiContext,
    ) {
        let world = self.world.get_mut();
        match command_name {
            "copy-display" => world.model_operation(&ModelOperation::CopyDisplayString(
                context.char_width_calcurator().clone(),
                |text| {
                    let _ = Clipboard::new().and_then(|mut context| context.set_text(text));
                },
            )),
            "look-current-and-centering" => {
                let _ = self
                    .rokid_max_action
                    .lock()
                    .map(|rokid_max_action| rokid_max_action.reset());
                world.look_current(CameraAdjustment::FitBothAndCentering)
            }
            _ => {}
        };
    }

    fn update_command_namespaces(&mut self) {
        self.store
            .set_current_namespaces(self.world.command_namespace().into_iter().chain([
                "kashikishi",
                "edit",
                "world",
                "system",
                "mode",
                "rokid-max",
                "action-recorder",
            ]));
    }
}

impl SimpleStateCallback for KashikishiCallback {
    fn init(&mut self, context: &UiContext) {
        // 初期状態で表示するワールドを設定する
        self.world = Box::new(StartWorld::new(context));
        self.world_name = "start";
        self.update_command_namespaces();

        // world にすでに表示されるグリフを追加する
        let mut chars = self.world.world_chars();
        // キャレットのグリフを追加する
        chars.insert(caret_char(text_buffer::caret::CaretType::Primary));
        chars.insert(caret_char(text_buffer::caret::CaretType::Mark));
        // IME のグリフを追加する
        chars.extend(ime_chars());
        context.register_string(chars.into_iter().collect::<String>());

        register_default_caret(context);
        register_default_border(context);

        if self.show_system_info {
            self.system_info_card = Some(SystemInfoCard::new(context));
        }

        // カメラを初期化する
        context.register_post_action(self.world.initial_camera_action());
    }

    fn resize(&mut self, window_size: WindowSize) {
        self.world.get_mut().change_window_size(window_size);
    }

    fn update(&mut self, context: &UiContext) {
        self.action_recorder.lock().unwrap().replay(context);

        self.world.update(context);
        let controls = if matches!(self.world_name, "category" | "tagbase") {
            let world = self.world.get();
            world
                .text_edit_controls()
                .map(|settings| (settings, world.camera_follow(), world.camera_tilt_keep()))
        } else {
            None
        };
        self.editor_controls.update(context, controls);
        self.outgoing_worlds
            .retain(|outgoing| !outgoing.fade.finished());
        for outgoing in self.outgoing_worlds.iter_mut() {
            outgoing.world.get_mut().update(context);
        }
        if self.info_panel_visible
            && let Some(card) = self.system_info_card.as_mut()
        {
            card.update(context);
        }

        let _ = self.rokid_max_action.lock().map(|rokid_max_action| {
            self.world
                .get_mut()
                .camera_operation(CameraOperation::UpdateEyeQuaternion(
                    rokid_max_action.quaternion(),
                ));
        });
    }

    fn input(&mut self, context: &UiContext, event: &WindowEvent) -> InputResult {
        if let Some(action) = self.store.winit_window_event_to_action(event) {
            // ユーザー入力が元になった action だけを記録する。
            // action() で記録すると SelectBox などが派生的に発行した action も記録され、再生時に二重に実行されてしまう。
            self.action_recorder.lock().unwrap().record(&action);
            self.action(context, action)
        } else {
            InputResult::Noop
        }
    }

    fn world(&self) -> Option<&dyn World> {
        Some(self.world.get())
    }

    fn world_mut(&mut self) -> Option<&mut dyn World> {
        Some(self.world.get_mut())
    }

    fn action(&mut self, context: &UiContext, mut action: Action) -> InputResult {
        if let Action::Command(namespace, name, ActionArgument::Point(point)) = &action
            && namespace.as_str() == "world"
            && matches!(name.as_str(), "move-to-click" | "move-to-click-with-mark")
            && !self.world.get().has_modal()
        {
            match self.editor_controls.click(context.window_size(), *point) {
                ui_support::ui::ControlClick::Outside => {}
                ui_support::ui::ControlClick::Surface => return InputResult::InputConsumed,
                ui_support::ui::ControlClick::Button(button_action) => action = button_action,
            }
        }
        if let Action::Command(namespace, name, _) = &action
            && namespace.as_str() == "world"
            && self.world.before_world_action(context, name.as_str())
        {
            return InputResult::InputConsumed;
        }
        let result = self
            .action_processor_store
            .process(&action, context, self.world.get_mut());
        if result != InputResult::Noop {
            match &result {
                // フォントの変更はコンフィグにも反映する
                InputResult::ChangeFont(font_name) => {
                    self.config.font = font_name.as_ref().map(|s| s.to_string())
                }
                InputResult::ChangeAsciiOverrideFont(font_name) => {
                    self.config.ascii_override_font = font_name.as_ref().map(|s| s.to_string())
                }
                InputResult::ChangeEmojiStyle(style) => {
                    self.config.color_emoji = *style == EmojiStyle::Color;
                }
                InputResult::ChangeColorTheme(color_theme) => {
                    self.config.editor_settings.set_color_theme(*color_theme);
                }
                InputResult::ChangeGlobalDirection(direction) => {
                    self.config.editor_settings.set_global_direction(*direction);
                }
                InputResult::ChangeOutlineFillRule(outline_fill_rule) => {
                    self.config
                        .editor_settings
                        .set_outline_fill_rule(*outline_fill_rule);
                }
                _ => {}
            }

            return result;
        }

        match action {
            Action::Command(category, name, _)
                if category.as_str() == "kashikishi"
                    && name.as_str() == editor_controls::TOGGLE_PANEL =>
            {
                self.editor_controls.toggle();
                InputResult::InputConsumed
            }
            Action::Command(category, name, _)
                if category.as_str() == "kashikishi" && name.as_str() == "toggle-info-panel" =>
            {
                self.info_panel_visible = !self.info_panel_visible;
                InputResult::InputConsumed
            }
            Action::Command(category, name, argument) => match &*category.to_string() {
                "world" => {
                    self.execute_world_action(&name, argument, context);
                    InputResult::InputConsumed
                }
                "mode" => {
                    let world: Option<(&'static str, Box<dyn ModalWorld>)> = match &*name
                        .to_string()
                    {
                        "start" => Some(("start", Box::new(StartWorld::new(context)))),
                        "category" => {
                            Some(("category", Box::new(CategorizedMemosWorld::new(context))))
                        }
                        "tagbase" => Some(("tagbase", Box::new(TagbaseMemosWorld::new(context)))),
                        "presentation" => Some((
                            "presentation",
                            Box::new(MarkdownPresentationWorld::new(context)),
                        )),
                        "help" => Some(("help", Box::new(HelpWorld::new(context)))),
                        _ => None,
                    };
                    if let Some((world_name, world)) = world {
                        self.world.graceful_exit();
                        let outgoing = std::mem::replace(&mut self.world, world);
                        self.outgoing_worlds.push(OutgoingWorld {
                            world: outgoing,
                            fade: FadeOut::start(WORLD_EXIT_DURATION),
                        });
                        self.world_name = world_name;
                        self.editor_controls.clear();
                        self.update_command_namespaces();
                        context.register_string(self.world.world_chars().into_iter().collect());
                        context.register_post_action(self.world.initial_camera_action());
                    }
                    InputResult::InputConsumed
                }
                _ => {
                    let (result, chars) = self
                        .world
                        .apply_action(context, Action::Command(category, name, argument));
                    context.register_string(chars.into_iter().collect());
                    result
                }
            },
            Action::Keytype(c) => {
                context.register_string(c.to_string());
                let action = EditorOperation::InsertChar(c);
                self.world.get_mut().editor_operation(&action);
                InputResult::InputConsumed
            }
            Action::ImeInput(value) => {
                context.register_string(value.clone());
                // インラインプレエディットをクリア
                self.world
                    .get_mut()
                    .model_operation(&ui_support::layout_engine::ModelOperation::SetPreedit(None));
                self.world
                    .get_mut()
                    .editor_operation(&EditorOperation::InsertString(value));
                InputResult::InputConsumed
            }
            Action::ImePreedit(value, position) => {
                context.register_string(value.clone());
                // フォーカス中の TextEdit にプレエディットを反映
                self.world.get_mut().model_operation(
                    &ui_support::layout_engine::ModelOperation::SetPreedit(Some((value, position))),
                );
                InputResult::InputConsumed
            }
            Action::ImeEnable => InputResult::Noop,
            Action::ImeDisable => InputResult::Noop,
        }
    }

    fn render(&mut self) -> RenderData<'_> {
        let world = self.world.get();
        // 退場中のワールドは現在のワールドのカメラで、奥に重ねて描画する
        let mut model_batches: Vec<_> = self
            .outgoing_worlds
            .iter()
            .flat_map(|outgoing| {
                let opacity = outgoing.fade.opacity();
                outgoing
                    .world
                    .get()
                    .render_batches()
                    .into_iter()
                    .map(move |mut batch| {
                        batch.opacity *= opacity;
                        batch
                    })
            })
            .collect();
        model_batches.extend(world.render_batches());

        if !world.has_modal() {
            let mut overlay_glyph_instances = Vec::new();
            let mut overlay_surface_instances = Vec::new();
            let mut overlay_vector_instances = Vec::new();
            if self.info_panel_visible {
                if let Some(card) = &self.system_info_card {
                    overlay_glyph_instances.extend(card.get_instances());
                    overlay_surface_instances.extend(card.get_surface_instances());
                    overlay_vector_instances.extend(card.get_vector_instances());
                }
                overlay_glyph_instances.extend(self.world.overlay_glyph_instances());
                overlay_surface_instances.extend(self.world.overlay_surface_instances());
                overlay_vector_instances.extend(self.world.overlay_vector_instances());
            }
            model_batches.push(ui_support::layout_engine::ModelRenderBatch {
                surface_instances: overlay_surface_instances,
                vector_instances: overlay_vector_instances,
                glyph_instances: overlay_glyph_instances,
                opacity: 1.0,
            });
            model_batches.extend(self.editor_controls.render_batch());
        }

        RenderData::from_batches(world.camera(), model_batches)
    }

    fn initial_editor_settings(&self) -> ui_support::editor_settings::EditorSettings {
        self.config.editor_settings.clone()
    }

    fn shutdown(&mut self, context: &UiContext) {
        self.world.graceful_exit();
        self.config.editor_settings = context.editor_settings();
        self.config.save();
    }

    fn snapshot_text(&self) -> Option<String> {
        Some(snapshot_text::world_snapshot_text(
            self.world_name,
            self.world.get(),
        ))
    }
}
