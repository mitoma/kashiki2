use glam::Vec2;
use stroke_parser::{Action, ActionArgument, CommandName, CommandNamespace};

use font_rasterizer::glyph_vertex_buffer::Direction;

use crate::ui::{SelectBox, SelectOption};
use crate::ui_context::{CharEasingsPreset, UiContext};

use crate::{
    action::add_model_to_world,
    camera::{CameraAdjustment, CameraOperation},
    layout_engine::{Model, ModelBorder, ModelOperation, RemovedModelType, World, WorldLayout},
    ui::TextInput,
};

use super::{ActionProcessor, InputResult};

macro_rules! world_processor {
    ( $proc_name:ident, $name:expr, $world_operation:ident ) => {
        pub struct $proc_name;
        impl ActionProcessor for $proc_name {
            fn namespace(&self) -> CommandNamespace {
                "world".into()
            }

            fn name(&self) -> CommandName {
                $name.into()
            }

            fn process(
                &self,
                arg: &ActionArgument,
                context: &UiContext,
                world: &mut dyn World,
            ) -> InputResult {
                $world_operation(arg, context, world);
                InputResult::InputConsumed
            }
        }
    };
}

world_processor!(WorldRemoveCurrent, "remove-current", remove_current);
fn remove_current(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    let was_split = matches!(world.layout(), WorldLayout::Split(_));
    let removed_model_type = world.remove_current();
    world.re_layout();
    match removed_model_type {
        RemovedModelType::Modal if world.camera_follow() || world.has_modal() => {
            world.look_current(CameraAdjustment::NoCare)
        }
        RemovedModelType::Modal => {}
        // 分割が続く場合は直近のフィット方法を維持する
        RemovedModelType::Normal if matches!(world.layout(), WorldLayout::Split(_)) => {
            world.look_current(CameraAdjustment::NoCare)
        }
        RemovedModelType::Normal if was_split => world.look_current(CameraAdjustment::FitBoth),
        RemovedModelType::Normal => world.look_prev(CameraAdjustment::NoCare),
    }
}

world_processor!(WorldResetZoom, "reset-zoom", reset_zoom);
fn reset_zoom(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.look_current(CameraAdjustment::FitBoth);
}

world_processor!(WorldLookCurrent, "look-current", look_current);
fn look_current(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.look_current(CameraAdjustment::NoCare);
}

fn arg_to_camera_adjustment(arg: &ActionArgument) -> CameraAdjustment {
    match arg {
        ActionArgument::String(camera_adjustment) => match camera_adjustment.as_str() {
            "fit-both" => CameraAdjustment::FitBoth,
            "fit-width" => CameraAdjustment::FitWidth,
            "fit-height" => CameraAdjustment::FitHeight,
            _ => CameraAdjustment::NoCare,
        },
        _ => CameraAdjustment::NoCare,
    }
}

world_processor!(WorldLookNext, "look-next", look_next);
fn look_next(arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    let adjustment = arg_to_camera_adjustment(arg);
    world.look_next(adjustment);
}

world_processor!(WorldLookPrev, "look-prev", look_prev);
fn look_prev(arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    let adjustment = arg_to_camera_adjustment(arg);
    world.look_prev(adjustment);
}

world_processor!(WorldSwapNext, "swap-next", swap_next);
fn swap_next(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.swap_next();
}

world_processor!(WorldSwapPrev, "swap-prev", swap_prev);
fn swap_prev(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.swap_prev();
}

world_processor!(WorldFitWidth, "fit-width", fit_width);
fn fit_width(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.look_current(CameraAdjustment::FitWidth);
}

world_processor!(WorldFitHeight, "fit-height", fit_height);
fn fit_height(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.look_current(CameraAdjustment::FitHeight);
}

world_processor!(WorldFitByDirection, "fit-by-direction", fit_by_direction);
fn fit_by_direction(_arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    if context.global_direction() == Direction::Horizontal {
        world.look_current(CameraAdjustment::FitWidth)
    } else {
        world.look_current(CameraAdjustment::FitHeight)
    }
}

world_processor!(WorldForward, "forward", forward);
fn forward(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.camera_operation(CameraOperation::Forward);
}

world_processor!(WorldBack, "back", back);
fn back(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.camera_operation(CameraOperation::Backward);
}

world_processor!(WorldChangeDirection, "change-direction", change_direction);
fn change_direction(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::ChangeDirection(None));
}

world_processor!(
    WorldToggleCameraFollow,
    "toggle-camera-follow",
    toggle_camera_follow
);
fn toggle_camera_follow(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    if world.text_edit_controls().is_some() {
        world.toggle_camera_follow();
    }
}

world_processor!(
    WorldToggleCameraTiltKeep,
    "toggle-camera-tilt-keep",
    toggle_camera_tilt_keep
);
fn toggle_camera_tilt_keep(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    if world.text_edit_controls().is_some() {
        world.toggle_camera_tilt_keep();
    }
}

world_processor!(
    WorldIncreaseFontSize,
    "increase-font-size",
    increase_font_size
);
fn increase_font_size(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::IncreaseFontSize);
}

world_processor!(
    WorldDecreaseFontSize,
    "decrease-font-size",
    decrease_font_size
);
fn decrease_font_size(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::DecreaseFontSize);
}

world_processor!(
    WorldIncreaseRowInterval,
    "increase-row-interval",
    increase_row_interval
);
fn increase_row_interval(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::IncreaseRowInterval);
}

world_processor!(
    WorldDecreaseRowInterval,
    "decrease-row-interval",
    decrease_row_interval
);
fn decrease_row_interval(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::DecreaseRowInterval);
}

world_processor!(
    WorldIncreaseColInterval,
    "increase-col-interval",
    increase_col_interval
);
fn increase_col_interval(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::IncreaseColInterval);
}

world_processor!(
    WorldDecreaseColInterval,
    "decrease-col-interval",
    decrease_col_interval
);
fn decrease_col_interval(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::DecreaseColInterval);
}

world_processor!(
    WorldIncreaseColScale,
    "increase-col-scale",
    increase_col_scale
);
fn increase_col_scale(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::IncreaseColScale);
}

world_processor!(
    WorldDecreaseColScale,
    "decrease-col-scale",
    decrease_col_scale
);
fn decrease_col_scale(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::DecreaseColScale);
}

world_processor!(
    WorldIncreaseRowScale,
    "increase-row-scale",
    increase_row_scale
);
fn increase_row_scale(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::IncreaseRowScale);
}

world_processor!(
    WorldDecreaseRowScale,
    "decrease-row-scale",
    decrease_row_scale
);
fn decrease_row_scale(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::DecreaseRowScale);
}

world_processor!(WorldToggleMinBound, "toggle-min-bound", toggle_min_bound);
fn toggle_min_bound(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::ToggleMinBound);
}

world_processor!(
    WorldTogglePsychedelic,
    "toggle-psychedelic",
    toggle_psychedelic
);
fn toggle_psychedelic(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::TogglePsychedelic);
}

world_processor!(WorldMoveToClick, "move-to-click", move_to_click);
fn move_to_click(arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    match arg {
        ActionArgument::Point((x, y)) => {
            world.move_to_position(Vec2::new(*x, *y), context.window_size(), false);
        }
        _ => { /* noop */ }
    }
}

world_processor!(
    WorldMoveToClickWithMark,
    "move-to-click-with-mark",
    move_to_click_with_mark
);
fn move_to_click_with_mark(arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    match arg {
        ActionArgument::Point((x, y)) => {
            world.move_to_position(Vec2::new(*x, *y), context.window_size(), true);
        }
        _ => { /* noop */ }
    }
}

world_processor!(WorldSplitHorizontal, "split-horizontal", split_horizontal);
fn split_horizontal(arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    split_world(
        arg,
        context,
        world,
        Direction::Horizontal,
        "split-horizontal",
    );
}

world_processor!(WorldSplitVertical, "split-vertical", split_vertical);
fn split_vertical(arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    split_world(arg, context, world, Direction::Vertical, "split-vertical");
}

fn split_world(
    arg: &ActionArgument,
    context: &UiContext,
    world: &mut dyn World,
    direction: Direction,
    command: &str,
) {
    match arg {
        ActionArgument::String(index) => {
            let Ok(index) = index.parse::<usize>() else {
                log::warn!("分割する文書の番号が不正です: {index}");
                return;
            };
            if let Err(error) = world.split(direction, index) {
                log::warn!("文書を分割できません: {error}");
            }
        }
        ActionArgument::None => {
            if world.has_modal() {
                log::warn!("モーダル表示中は分割できません");
                return;
            }
            let options = other_model_options(world, command);
            if options.is_empty() {
                log::warn!("分割するには2つ以上の文書を開いてください");
                return;
            }
            let modal = SelectBox::new_without_action_name(
                context,
                "もう一方の Pane に表示する文書を選択してください".into(),
                options,
                None,
            );
            context.register_string(modal.to_string());
            world.add_modal(Box::new(modal));
            world.look_modal(CameraAdjustment::FitBoth);
        }
        _ => log::warn!("文書の分割には文書番号か引数なしを指定してください"),
    }
}

// フォーカス中以外の文書を、選択時に world の command へ文書番号を渡す選択肢にする
fn other_model_options(world: &dyn World, command: &str) -> Vec<SelectOption> {
    world
        .strings()
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != world.focus())
        .map(|(index, text)| {
            let title = text
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("（空の文書）");
            SelectOption::new(
                format!(
                    "{}: {}",
                    index + 1,
                    title.chars().take(80).collect::<String>()
                ),
                Action::new_command_with_argument("world", command, &index.to_string()),
            )
        })
        .collect()
}

world_processor!(WorldSwitchModel, "switch-model", switch_model);
fn switch_model(arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    match arg {
        ActionArgument::String(index) => {
            let Ok(index) = index.parse::<usize>() else {
                log::warn!("切り替える文書の番号が不正です: {index}");
                return;
            };
            if let Err(error) = world.switch_model(index) {
                log::warn!("文書を切り替えられません: {error}");
            }
        }
        ActionArgument::None => {
            if world.has_modal() {
                log::warn!("モーダル表示中は文書を切り替えられません");
                return;
            }
            let options = other_model_options(world, "switch-model");
            if options.is_empty() {
                log::warn!("切り替えられる文書がありません");
                return;
            }
            let modal = SelectBox::new_without_action_name(
                context,
                "表示する文書を選択してください".into(),
                options,
                None,
            );
            context.register_string(modal.to_string());
            world.add_modal(Box::new(modal));
            world.look_modal(CameraAdjustment::FitBoth);
        }
        _ => log::warn!("文書の切り替えには文書番号か引数なしを指定してください"),
    }
}

world_processor!(WorldLookOtherPane, "look-other-pane", look_other_pane);
fn look_other_pane(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.look_other_pane();
}

world_processor!(WorldUnsplit, "unsplit", unsplit);
fn unsplit(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.change_layout(WorldLayout::Liner);
    world.re_layout();
    world.look_current(CameraAdjustment::FitBoth);
}

world_processor!(WorldChangeLayoutUi, "change-layout-ui", change_layout_ui);
fn change_layout_ui(_arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    let options = vec![
        SelectOption::new(
            "直線".into(),
            Action::new_command_with_argument("world", "change-layout", "line"),
        ),
        SelectOption::new(
            "円".into(),
            Action::new_command_with_argument("world", "change-layout", "circle"),
        ),
        SelectOption::new(
            "2 Pane: Vertical（左右分割）".into(),
            Action::new_command("world", "split-vertical"),
        ),
        SelectOption::new(
            "2 Pane: Horizontal（上下分割）".into(),
            Action::new_command("world", "split-horizontal"),
        ),
    ];
    let modal = SelectBox::new_without_action_name(
        context,
        "レイアウトを選択してください".into(),
        options,
        None,
    );
    context.register_string(modal.to_string());
    world.add_modal(Box::new(modal));
    world.look_modal(CameraAdjustment::FitBoth);
}

world_processor!(WorldChangeLayout, "change-layout", change_layout);
fn change_layout(arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    match arg {
        ActionArgument::String(layout_name) => {
            let layout = match layout_name.as_str() {
                "line" => WorldLayout::Liner,
                "circle" => WorldLayout::Circle,
                "split-vertical" => {
                    split_vertical(&ActionArgument::None, context, world);
                    return;
                }
                "split-horizontal" => {
                    split_horizontal(&ActionArgument::None, context, world);
                    return;
                }
                _ => {
                    log::warn!("不明なレイアウトです: {layout_name}");
                    return;
                }
            };
            world.change_layout(layout);
        }
        _ => world.change_layout(world.layout().next()),
    }
}

world_processor!(WorldSetModelBorder, "set-model-border", set_model_border);
fn set_model_border(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::SetModelBorder(ModelBorder::Rounded));
}

world_processor!(
    WorldUnsetModelBorder,
    "unset-model-border",
    unset_model_border
);
fn unset_model_border(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::SetModelBorder(ModelBorder::None));
}

world_processor!(WorldChangeMaxColUi, "change-max-col-ui", change_max_col_ui);
fn change_max_col_ui(_arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    log::info!("fooo");
    let modal = TextInput::new(
        context,
        "変更後の文字数を指定してください".into(),
        Some("60".into()),
        Action::new_command("world", "change-max-col"),
    );
    add_model_to_world(context, world, Box::new(modal));
}

world_processor!(WorldChangeMaxCol, "change-max-col", change_max_col);
fn change_max_col(arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    log::info!("Changing max col. {}", arg);
    match arg {
        ActionArgument::String2(new_max_col, _) => {
            let new_max_col = new_max_col.parse::<usize>().unwrap_or(60);
            world.model_operation(&ModelOperation::SetMaxCol(new_max_col));
        }
        _ => {
            // Handle invalid argument
        }
    }
}

world_processor!(WorldIncreaseMaxCol, "increase-max-col", increase_max_col);
fn increase_max_col(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::IncreaseMaxCol);
}

world_processor!(WorldDecreaseMaxCol, "decrease-max-col", decrease_max_col);
fn decrease_max_col(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::DecreaseMaxCol);
}

world_processor!(
    WorldMovePhysicalPrevious,
    "move-physical-previous",
    move_physical_previous
);
fn move_physical_previous(_arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::MovePhysicalPrevious(
        context.char_width_calcurator().clone(),
    ));
}

world_processor!(
    WorldMovePhysicalNext,
    "move-physical-next",
    move_physical_next
);
fn move_physical_next(_arg: &ActionArgument, context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::MovePhysicalNext(
        context.char_width_calcurator().clone(),
    ));
}

world_processor!(
    WorldToggleHighlightMode,
    "toggle-highlight-mode",
    toggle_highlight_mode
);
fn toggle_highlight_mode(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.model_operation(&ModelOperation::ToggleHighlightMode);
}

world_processor!(
    WorldChangeCharEasingsPresetUi,
    "change-char-easings-preset-ui",
    change_char_easings_preset_ui
);
fn change_char_easings_preset_ui(
    _arg: &ActionArgument,
    context: &UiContext,
    world: &mut dyn World,
) {
    let options = vec![
        SelectOption::new(
            "デフォルト".into(),
            Action::new_command_with_argument("world", "change-char-easings-preset", "default"),
        ),
        SelectOption::new(
            "ポップな動き".into(),
            Action::new_command_with_argument("world", "change-char-easings-preset", "poppy"),
        ),
        SelectOption::new(
            "クールな動き".into(),
            Action::new_command_with_argument("world", "change-char-easings-preset", "cool"),
        ),
        SelectOption::new(
            "エネルギッシュな動き".into(),
            Action::new_command_with_argument("world", "change-char-easings-preset", "energetic"),
        ),
        SelectOption::new(
            "優しい動き".into(),
            Action::new_command_with_argument("world", "change-char-easings-preset", "gentle"),
        ),
        SelectOption::new(
            "ミニマルな動き".into(),
            Action::new_command_with_argument("world", "change-char-easings-preset", "minimal"),
        ),
    ];

    let modal = SelectBox::new(
        context,
        "文字のイージングテーマを選択してください".into(),
        options,
        None,
    );
    add_model_to_world(context, world, Box::new(modal));
}

world_processor!(
    WorldChangeCharEasingsPreset,
    "change-char-easings-preset",
    change_char_easings_preset
);
fn change_char_easings_preset(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    match _arg {
        ActionArgument::String(preset_name) => {
            let preset = match preset_name.as_str() {
                "default" => CharEasingsPreset::Default,
                "poppy" => CharEasingsPreset::Poppy,
                "cool" => CharEasingsPreset::Cool,
                "energetic" => CharEasingsPreset::Energetic,
                "gentle" => CharEasingsPreset::Gentle,
                "minimal" => CharEasingsPreset::Minimal,
                _ => CharEasingsPreset::Default,
            };
            world.change_char_easings_preset(preset);
        }
        _ => {
            // Handle invalid argument
        }
    }
}

world_processor!(WorldCameraMoveUp, "camera-move-up", camera_move_up);
fn camera_move_up(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.camera_operation(CameraOperation::Up);
}

world_processor!(WorldCameraMoveDown, "camera-move-down", camera_move_down);
fn camera_move_down(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.camera_operation(CameraOperation::Down);
}
world_processor!(WorldCameraMoveLeft, "camera-move-left", camera_move_left);
fn camera_move_left(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.camera_operation(CameraOperation::Left);
}
world_processor!(WorldCameraMoveRight, "camera-move-right", camera_move_right);
fn camera_move_right(_arg: &ActionArgument, _context: &UiContext, world: &mut dyn World) {
    world.camera_operation(CameraOperation::Right);
}
