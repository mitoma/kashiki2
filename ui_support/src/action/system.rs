use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
};

use log::info;
use stroke_parser::{Action, ActionArgument, CommandName, CommandNamespace};

use font_collector::EmojiStyle;
use font_rasterizer::{
    color_theme::ColorTheme, context::WindowSize, rasterizer_renderrer::OutlineFillRule,
};

use crate::{
    camera::CameraAdjustment,
    editor_settings::EditorCaretLens,
    layout_engine::{Model, World},
    ui::{FileChooser, SelectBox, SelectOption},
    ui_context::UiContext,
};

use super::{ActionProcessor, InputResult};

pub struct SystemExit;
impl ActionProcessor for SystemExit {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "exit".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        InputResult::SendExit
    }
}

pub struct SystemToggleFullscreen;
impl ActionProcessor for SystemToggleFullscreen {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "toggle-fullscreen".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        InputResult::ToggleFullScreen
    }
}

pub struct SystemToggleTitlebar;
impl ActionProcessor for SystemToggleTitlebar {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "toggle-titlebar".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        InputResult::ToggleDecorations
    }
}

pub struct SystemRebuildRasterizerPipeline;
impl ActionProcessor for SystemRebuildRasterizerPipeline {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "rebuild-rasterizer-pipeline".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        InputResult::ChangeWindowSize(context.window_size())
    }
}

pub struct SystemChangeThemeUi;
impl ActionProcessor for SystemChangeThemeUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-theme-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let options = vec![
            SelectOption::new(
                "Solarized Blackback".to_string(),
                Action::new_command_with_argument("system", "change-theme", "black"),
            ),
            SelectOption::new(
                "Solarized Dark".to_string(),
                Action::new_command_with_argument("system", "change-theme", "dark"),
            ),
            SelectOption::new(
                "Solarized Light".to_string(),
                Action::new_command_with_argument("system", "change-theme", "light"),
            ),
            SelectOption::new(
                "High Contrast Light".to_string(),
                Action::new_command_with_argument("system", "change-theme", "high-contrast-light"),
            ),
            SelectOption::new(
                "High Contrast Dark".to_string(),
                Action::new_command_with_argument("system", "change-theme", "high-contrast-dark"),
            ),
            SelectOption::new(
                "Warm Light".to_string(),
                Action::new_command_with_argument("system", "change-theme", "warm-light"),
            ),
            SelectOption::new(
                "Warm Dark".to_string(),
                Action::new_command_with_argument("system", "change-theme", "warm-dark"),
            ),
            SelectOption::new(
                "Cool Light".to_string(),
                Action::new_command_with_argument("system", "change-theme", "cool-light"),
            ),
            SelectOption::new(
                "Cool Dark".to_string(),
                Action::new_command_with_argument("system", "change-theme", "cool-dark"),
            ),
            SelectOption::new(
                "Vivid".to_string(),
                Action::new_command_with_argument("system", "change-theme", "vivid"),
            ),
        ];
        let model = SelectBox::new(
            context,
            "カラーテーマを選択して下さい".to_string(),
            options,
            None,
        );
        context.register_string(model.to_string());
        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);

        InputResult::InputConsumed
    }
}

pub struct SystemChangeTheme;
impl ActionProcessor for SystemChangeTheme {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-theme".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        if let ActionArgument::String(theme) = arg {
            let theme = match theme.as_str() {
                "light" => ColorTheme::SolarizedLight,
                "dark" => ColorTheme::SolarizedDark,
                "black" => ColorTheme::SolarizedBlackback,
                "high-contrast-light" => ColorTheme::HighContrastLight,
                "high-contrast-dark" => ColorTheme::HighContrastDark,
                "warm-light" => ColorTheme::WarmLight,
                "warm-dark" => ColorTheme::WarmDark,
                "cool-light" => ColorTheme::CoolLight,
                "cool-dark" => ColorTheme::CoolDark,
                "vivid" => ColorTheme::Vivid,
                _ => return InputResult::Noop,
            };
            InputResult::ChangeColorTheme(theme)
        } else {
            InputResult::Noop
        }
    }
}

pub struct SystemChangeOutlineFillRuleUi;
impl ActionProcessor for SystemChangeOutlineFillRuleUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-outline-fill-rule-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let options = vec![
            SelectOption::new(
                "Non-Zero".to_string(),
                Action::new_command_with_argument("system", "change-outline-fill-rule", "non-zero"),
            ),
            SelectOption::new(
                "Even-Odd".to_string(),
                Action::new_command_with_argument("system", "change-outline-fill-rule", "even-odd"),
            ),
        ];
        let model = SelectBox::new_without_action_name(
            context,
            "塗りつぶしルールを選択してください".to_string(),
            options,
            None,
        );
        context.register_string(model.to_string());
        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);

        InputResult::InputConsumed
    }
}

pub struct SystemChangeOutlineFillRule;
impl ActionProcessor for SystemChangeOutlineFillRule {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-outline-fill-rule".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        if let ActionArgument::String(fill_rule) = arg {
            let fill_rule = match fill_rule.as_str() {
                "even-odd" => OutlineFillRule::EvenOdd,
                "non-zero" => OutlineFillRule::NonZero,
                _ => return InputResult::Noop,
            };
            InputResult::ChangeOutlineFillRule(fill_rule)
        } else {
            InputResult::Noop
        }
    }
}

pub struct SystemChangeCaretLensUi;
impl ActionProcessor for SystemChangeCaretLensUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-caret-lens-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let options = EditorCaretLens::ALL
            .into_iter()
            .map(|lens| {
                SelectOption::new(
                    lens.label().to_string(),
                    Action::new_command_with_argument("system", "change-caret-lens", lens.name()),
                )
            })
            .collect();
        let model = SelectBox::new_without_action_name(
            context,
            "キャレットのルーペを選択してください".to_string(),
            options,
            None,
        );
        context.register_string(model.to_string());
        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);

        InputResult::InputConsumed
    }
}

pub struct SystemChangeCaretLens;
impl ActionProcessor for SystemChangeCaretLens {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-caret-lens".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        let ActionArgument::String(name) = arg else {
            return InputResult::Noop;
        };
        let Some(lens) = EditorCaretLens::from_name(name) else {
            return InputResult::Noop;
        };
        context.update_editor_settings(|settings| settings.caret_lens = lens);
        InputResult::InputConsumed
    }
}

pub struct SystemChangeGlobalDirection;
impl ActionProcessor for SystemChangeGlobalDirection {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-global-direction".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        InputResult::ChangeGlobalDirection(context.global_direction().toggle())
    }
}

pub struct SystemChangeWindowSizeUi;
impl ActionProcessor for SystemChangeWindowSizeUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-window-size-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let options = vec![
            SelectOption::new(
                "800x600 [4:3]".to_string(),
                Action::Command(
                    "system".into(),
                    "change-window-size".into(),
                    ActionArgument::Point((800.0, 600.0)),
                ),
            ),
            SelectOption::new(
                "1200x900 [4:3]".to_string(),
                Action::Command(
                    "system".into(),
                    "change-window-size".into(),
                    ActionArgument::Point((1200.0, 900.0)),
                ),
            ),
            SelectOption::new(
                "800x450 [16:9]".to_string(),
                Action::Command(
                    "system".into(),
                    "change-window-size".into(),
                    ActionArgument::Point((800.0, 450.0)),
                ),
            ),
            SelectOption::new(
                "1200x675 [16:9]".to_string(),
                Action::Command(
                    "system".into(),
                    "change-window-size".into(),
                    ActionArgument::Point((1200.0, 675.0)),
                ),
            ),
            SelectOption::new(
                "500x500 [1:1]".to_string(),
                Action::Command(
                    "system".into(),
                    "change-window-size".into(),
                    ActionArgument::Point((500.0, 500.0)),
                ),
            ),
            SelectOption::new(
                "1000x1000 [1:1]".to_string(),
                Action::Command(
                    "system".into(),
                    "change-window-size".into(),
                    ActionArgument::Point((1000.0, 1000.0)),
                ),
            ),
        ];
        let model = SelectBox::new(
            context,
            "画面サイズを選択してください".to_string(),
            options,
            None,
        );
        context.register_string(model.to_string());
        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);

        InputResult::InputConsumed
    }
}

pub struct SystemChangeWindowSize;
impl ActionProcessor for SystemChangeWindowSize {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-window-size".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        match *arg {
            ActionArgument::Point((width, height)) => {
                InputResult::ChangeWindowSize(WindowSize::new(width as u32, height as u32))
            }
            _ => InputResult::Noop,
        }
    }
}

pub struct SystemChangeFontUi;
impl ActionProcessor for SystemChangeFontUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-font-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let mut options = vec![SelectOption::new(
            "デフォルトフォント".to_string(),
            Action::new_command("system", "change-font"),
        )];
        options.extend(
            context
                .font_repository()
                .list_font_names()
                .iter()
                .map(|name| {
                    SelectOption::new(
                        name.clone(),
                        Action::new_command_with_argument("system", "change-font", name),
                    )
                }),
        );

        let model = SelectBox::new_without_action_name(
            context,
            "フォントを選択してください".to_string(),
            options,
            None,
        );
        context.register_string(model.to_string());
        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);

        InputResult::InputConsumed
    }
}

pub struct SystemChangeFont;
impl ActionProcessor for SystemChangeFont {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-font".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        if let ActionArgument::String(font_name) = arg {
            InputResult::ChangeFont(Some(font_name.clone()))
        } else {
            InputResult::ChangeFont(None)
        }
    }
}

pub struct SystemChangeAsciiFontUi;
impl ActionProcessor for SystemChangeAsciiFontUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-ascii-font-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let mut options = vec![SelectOption::new(
            "ASCII フォント上書きを無効化".to_string(),
            Action::new_command("system", "change-ascii-font"),
        )];

        options.extend(
            context
                .font_repository()
                .list_font_names()
                .iter()
                .map(|name| {
                    SelectOption::new(
                        name.clone(),
                        Action::new_command_with_argument("system", "change-ascii-font", name),
                    )
                }),
        );

        let model = SelectBox::new_without_action_name(
            context,
            "ASCII 文字用フォントを選択してください".to_string(),
            options,
            None,
        );
        context.register_string(model.to_string());
        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);

        InputResult::InputConsumed
    }
}

pub struct SystemChangeAsciiFont;
impl ActionProcessor for SystemChangeAsciiFont {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-ascii-font".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        if let ActionArgument::String(font_name) = arg {
            InputResult::ChangeAsciiOverrideFont(Some(font_name.clone()))
        } else {
            InputResult::ChangeAsciiOverrideFont(None)
        }
    }
}

pub struct SystemChangeEmojiFontUi;
impl ActionProcessor for SystemChangeEmojiFontUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-emoji-font-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let options = [
            ("白黒の絵文字", EmojiStyle::Monochrome),
            ("カラーの絵文字", EmojiStyle::Color),
        ]
        .into_iter()
        .map(|(label, style)| {
            SelectOption::new(
                label.to_string(),
                Action::new_command_with_argument(
                    "system",
                    "change-emoji-font",
                    emoji_style_name(style),
                ),
            )
        })
        .collect();
        let model = SelectBox::new_without_action_name(
            context,
            "絵文字フォントを選択してください".to_string(),
            options,
            None,
        );
        context.register_string(model.to_string());
        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);

        InputResult::InputConsumed
    }
}

pub fn emoji_style_name(style: EmojiStyle) -> &'static str {
    match style {
        EmojiStyle::Monochrome => "monochrome",
        EmojiStyle::Color => "color",
    }
}

pub fn emoji_style_from_name(name: &str) -> Option<EmojiStyle> {
    match name {
        "monochrome" => Some(EmojiStyle::Monochrome),
        "color" => Some(EmojiStyle::Color),
        _ => None,
    }
}

pub struct SystemChangeEmojiFont;
impl ActionProcessor for SystemChangeEmojiFont {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-emoji-font".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        match arg {
            ActionArgument::String(name) => match emoji_style_from_name(name) {
                Some(style) => InputResult::ChangeEmojiStyle(style),
                None => {
                    log::warn!("不明な絵文字フォントの種類です: {name}");
                    InputResult::Noop
                }
            },
            _ => InputResult::Noop,
        }
    }
}

pub struct SystemChangeQualityUi;
impl ActionProcessor for SystemChangeQualityUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-quality-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let options = vec![
            SelectOption::new(
                "Very High".to_string(),
                Action::new_command_with_argument("system", "change-quality", "very-high"),
            ),
            SelectOption::new(
                "High".to_string(),
                Action::new_command_with_argument("system", "change-quality", "high"),
            ),
            SelectOption::new(
                "Medium".to_string(),
                Action::new_command_with_argument("system", "change-quality", "medium"),
            ),
            SelectOption::new(
                "Low".to_string(),
                Action::new_command_with_argument("system", "change-quality", "low"),
            ),
            SelectOption::new(
                "Very Low".to_string(),
                Action::new_command_with_argument("system", "change-quality", "very-low"),
            ),
            SelectOption::new(
                "VGA(640x480)".to_string(),
                Action::new_command_with_argument("system", "change-quality", "vga"),
            ),
            SelectOption::new(
                "Famicon(256x240)".to_string(),
                Action::new_command_with_argument("system", "change-quality", "famicon"),
            ),
        ];
        let model = SelectBox::new_without_action_name(
            context,
            "画質を選択してください".to_string(),
            options,
            None,
        );
        context.register_string(model.to_string());
        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);

        InputResult::InputConsumed
    }
}

pub struct SystemChangeQuality;
impl ActionProcessor for SystemChangeQuality {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-quality".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        if let ActionArgument::String(quarity) = arg {
            let q = match quarity.as_str() {
                "very-high" => font_rasterizer::rasterizer_pipeline::Quarity::VeryHigh,
                "high" => font_rasterizer::rasterizer_pipeline::Quarity::High,
                "medium" => font_rasterizer::rasterizer_pipeline::Quarity::Middle,
                "low" => font_rasterizer::rasterizer_pipeline::Quarity::Low,
                "very-low" => font_rasterizer::rasterizer_pipeline::Quarity::VeryLow,
                "vga" => font_rasterizer::rasterizer_pipeline::Quarity::Fixed(640, 480),
                "famicon" => font_rasterizer::rasterizer_pipeline::Quarity::Fixed(256, 240),
                _ => return InputResult::Noop,
            };
            InputResult::ChangeQuarity(q)
        } else {
            InputResult::Noop
        }
    }
}

pub struct SystemSelectBackgroundImageUi;
impl ActionProcessor for SystemSelectBackgroundImageUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "select-background-image-ui".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let mut options = Vec::new();

        let current_dir = if let ActionArgument::String(path) = arg {
            PathBuf::from(path)
        } else {
            std::env::current_dir().unwrap()
        };

        if let Some(parent_dir) = current_dir.parent() {
            options.push(SelectOption::new(
                "📁 ../".to_string(),
                Action::new_command_with_argument(
                    "system",
                    "select-background-image-ui",
                    parent_dir.to_str().unwrap(),
                ),
            ));
        }

        let Ok(dir) = std::fs::read_dir(current_dir) else {
            // TODO ここで UI にエラーを表示できるといいな。world にエラーを表示するメソッドを追加する？
            return InputResult::Noop;
        };

        for entry in dir {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                options.push(SelectOption::new(
                    format!("📁 {}", path.file_name().unwrap().to_str().unwrap()),
                    Action::new_command_with_argument(
                        "system",
                        "select-background-image-ui",
                        path.to_str().unwrap(),
                    ),
                ));
            } else if path.is_file() {
                info!("path: {:?}", path);

                let is_image_file = std::fs::File::open(&path)
                    .map(|f| {
                        let mut buf_reader = BufReader::new(f);
                        let buf = buf_reader.fill_buf().unwrap();
                        let format = image::guess_format(buf);
                        info!("format: {:?}", format);
                        format.is_ok()
                    })
                    .unwrap_or(false);
                if !is_image_file {
                    continue;
                }
                options.push(SelectOption::new(
                    format!("🖼 {}", path.file_name().unwrap().to_str().unwrap()),
                    Action::new_command_with_argument(
                        "system",
                        "change-background-image",
                        path.to_str().unwrap(),
                    ),
                ));
            }
        }

        options.push(SelectOption::new(
            "🚫 背景画像を使わない".to_string(),
            Action::new_command("system", "change-background-image"),
        ));

        let model = SelectBox::new_without_action_name(
            context,
            "背景画像を選択する".to_string(),
            options,
            None,
        );
        let model_string = model.to_string();
        context.register_string(model_string);

        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);

        InputResult::InputConsumed
    }
}

pub struct SystemChangeBackgroundImage;
impl ActionProcessor for SystemChangeBackgroundImage {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-background-image".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        match arg {
            ActionArgument::String(path) => {
                let image =
                    image::open(path).unwrap_or_else(|_| panic!("Failed to open image: {}", path));
                InputResult::ChangeBackgroundImage(Some(image))
            }
            _ => InputResult::ChangeBackgroundImage(None),
        }
    }
}

pub struct SystemSelectShaderArtUi;
impl ActionProcessor for SystemSelectShaderArtUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "select-shader-art-ui".into()
    }

    fn process(
        &self,
        _arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        let mut options: Vec<SelectOption> = font_rasterizer::builtin_shader_art::BUILTIN_SHADERS
            .iter()
            .map(|shader| {
                SelectOption::new(
                    format!("🎨 {}", shader.display_name),
                    Action::new_command_with_argument("system", "change-shader-art", shader.name),
                )
            })
            .collect();

        options.push(SelectOption::new(
            "🚫 シェーダーアートを使わない".to_string(),
            Action::new_command("system", "change-shader-art"),
        ));

        let model = SelectBox::new_without_action_name(
            context,
            "シェーダーアートを選択する".to_string(),
            options,
            None,
        );
        let model_string = model.to_string();
        context.register_string(model_string);

        world.add_modal(Box::new(model));
        world.re_layout();
        world.look_modal(CameraAdjustment::FitBoth);

        InputResult::InputConsumed
    }
}

pub struct SystemChangeShaderArt;
impl ActionProcessor for SystemChangeShaderArt {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "change-shader-art".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        _context: &UiContext,
        _world: &mut dyn World,
    ) -> InputResult {
        match arg {
            ActionArgument::String(name) => {
                match font_rasterizer::builtin_shader_art::find_by_name(name) {
                    Some(source) => InputResult::ChangeShaderArt(Some(source.to_string())),
                    None => {
                        log::warn!("組み込みシェーダー '{}' が見つかりません", name);
                        InputResult::Noop
                    }
                }
            }
            _ => InputResult::ChangeShaderArt(None),
        }
    }
}

pub struct SystemFileChooserUi;
impl ActionProcessor for SystemFileChooserUi {
    fn namespace(&self) -> CommandNamespace {
        "system".into()
    }

    fn name(&self) -> CommandName {
        "file-chooser-ui".into()
    }

    fn process(
        &self,
        arg: &ActionArgument,
        context: &UiContext,
        world: &mut dyn World,
    ) -> InputResult {
        info!("SystemFileChooserUi: arg={:?}", arg);
        if let ActionArgument::String4(path, message, namespace, name) = arg {
            let model = FileChooser::new(
                context,
                &PathBuf::from(path),
                message,
                Action::new_command(namespace, name),
            );
            context.register_string(model.to_string());
            world.add_modal(Box::new(model));
            world.re_layout();
            world.look_modal(CameraAdjustment::FitBoth);
            InputResult::InputConsumed
        } else {
            InputResult::Noop
        }
    }
}
