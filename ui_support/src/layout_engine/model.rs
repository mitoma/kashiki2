use std::sync::Arc;

use glam::{Mat4, Quat, Vec2, Vec3};
use phisical_layouter::CharWidthResolver;
use serde::Serialize;
use text_buffer::{action::EditorOperation, buffer::BufferChar};

use font_rasterizer::{
    context::WindowSize, glyph_instances::GlyphInstances, glyph_vertex_buffer::Direction,
    vector_instances::VectorInstances,
};

use crate::{
    camera::Camera,
    ui_context::{CharEasingsPreset, HighlightMode, UiContext},
};

/// ウィンドウ内の物理ピクセル座標で文字候補を比較する。
pub struct ClickQuery {
    position: Vec2,
    viewport: Vec2,
    view_projection: Mat4,
}

impl ClickQuery {
    pub(crate) fn new(position: Vec2, window_size: WindowSize, view_projection: Mat4) -> Self {
        Self {
            position,
            viewport: Vec2::new(window_size.width as f32, window_size.height as f32),
            view_projection,
        }
    }

    pub fn distance_squared(&self, world_position: Vec3) -> Option<f32> {
        let clip = self.view_projection * world_position.extend(1.0);
        if !clip.is_finite()
            || clip.w <= 0.0
            || clip.x.abs() > clip.w
            || clip.y.abs() > clip.w
            || !(0.0..=clip.w).contains(&clip.z)
        {
            return None;
        }
        let screen_position =
            Vec2::new(1.0 + clip.x / clip.w, 1.0 - clip.y / clip.w) * self.viewport / 2.0;
        Some(screen_position.distance_squared(self.position))
    }

    pub(crate) fn model_position(&self, attributes: &ModelAttributes) -> Option<Vec3> {
        let ndc = self.position * 2.0 / self.viewport;
        let inverse = self.view_projection.inverse();
        let near = inverse.project_point3(Vec3::new(ndc.x - 1.0, 1.0 - ndc.y, 0.0));
        let far = inverse.project_point3(Vec3::new(ndc.x - 1.0, 1.0 - ndc.y, 1.0));
        let ray = far - near;
        let normal = attributes.rotation * Vec3::Z;
        let origin = attributes.position - attributes.center.extend(0.0);
        let distance = normal.dot(ray);
        if !distance.is_finite() || distance.abs() < f32::EPSILON {
            return None;
        }
        let point = near + ray * (normal.dot(origin - near) / distance);
        self.distance_squared(point)?;
        Some(attributes.rotation.inverse() * (point - origin))
    }
}

/// キャレット移動の対象となる文字と、その文字を持つモデル。
pub struct ClickTarget<'a> {
    pub distance_squared: f32,
    pub character: BufferChar,
    pub model: &'a mut dyn Model,
}

/// IME 候補ウィンドウの位置合わせに使うキャレット領域。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImeCursorArea {
    /// キャレットを囲む四隅（ワールド座標）
    pub corners: [Vec3; 4],
    /// 投影後に加える物理ピクセル単位のずれ（右・下が正）
    pub screen_offset: Vec2,
    /// アニメーション途中の、いま描画されているキャレットの中心（ワールド座標）。
    /// corners と違い目標値ではなく、IME 用のずらしも含まない
    pub caret: Vec3,
}

impl ImeCursorArea {
    pub fn new(corners: [Vec3; 4]) -> Self {
        Self {
            corners,
            screen_offset: Vec2::ZERO,
            caret: corners.into_iter().sum::<Vec3>() / 4.0,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize)]
pub enum ModelBorder {
    #[default]
    None,
    Square,
    Rounded,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum ModelSurfaceStyle {
    #[default]
    None,
    // カラーテーマの背景色で面を塗る。alpha は 0.0(透明)〜1.0(不透明)。
    ThemeBackground {
        alpha: f32,
    },
    // カラーテーマのハイライト色で面を塗る。alpha は 0.0(透明)〜1.0(不透明)。
    ThemeBackgroundHighlight {
        alpha: f32,
    },
    // RGBA で指定した色で面を塗る。
    Color([f32; 4]),
}

impl ModelSurfaceStyle {
    pub const OPAQUE_THEME_BACKGROUND: Self = Self::ThemeBackground { alpha: 1.0 };
    pub const OPAQUE_THEME_BACKGROUND_HIGHLIGHT: Self =
        Self::ThemeBackgroundHighlight { alpha: 0.9 };
}

pub const MODEL_SURFACE_SVG_KEY: &str = "model_surface";

#[derive(Debug, Clone, Serialize)]
pub struct DebugModelNode {
    pub name: &'static str,
    pub border: ModelBorder,
    pub position: [f32; 3],
    pub last_position: [f32; 3],
    pub focus_position: [f32; 3],
    pub rotation: [f32; 4],
    pub bound: [f32; 2],
    pub current_bound: [f32; 2],
    pub in_animation: bool,
    pub projected_center_ndc: [f32; 2],
    pub projected_quad_ndc: [[f32; 2]; 4],
    pub children: Vec<DebugModelNode>,
    pub details: DebugModelDetails,
}

impl DebugModelNode {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        name: &'static str,
        border: ModelBorder,
        position: [f32; 3],
        last_position: [f32; 3],
        focus_position: [f32; 3],
        rotation: [f32; 4],
        bound: [f32; 2],
        current_bound: [f32; 2],
        in_animation: bool,
        children: Vec<DebugModelNode>,
        details: DebugModelDetails,
        camera: &Camera,
    ) -> Self {
        let (projected_center_ndc, projected_quad_ndc) =
            project_model_quad(camera, position, rotation, current_bound);
        Self {
            name,
            border,
            position,
            last_position,
            focus_position,
            rotation,
            bound,
            current_bound,
            in_animation,
            projected_center_ndc,
            projected_quad_ndc,
            children,
            details,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum DebugModelDetails {
    None,
    StackLayout(DebugStackLayoutSnapshot),
    TextEdit(DebugTextEditSnapshot),
    TextInput(DebugTextInputSnapshot),
    SelectBox(DebugSelectBoxSnapshot),
    SingleSvg(DebugSingleSvgSnapshot),
}

#[derive(Debug, Clone, Serialize)]
pub struct DebugStackLayoutSnapshot {
    pub direction: &'static str,
    pub margin: [f32; 2],
    pub focus_model_index: Option<usize>,
    pub focus_to_model: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DebugTextEditSnapshot {
    pub direction: &'static str,
    pub row_interval: f32,
    pub col_interval: f32,
    pub row_scale: f32,
    pub col_scale: f32,
    pub max_col: usize,
    pub min_bound: [f32; 2],
    pub instance_scale: [f32; 2],
    pub text: String,
    pub line_count: usize,
    pub char_count: usize,
    pub highlight_mode: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct DebugTextInputSnapshot {
    pub default_input: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DebugSelectBoxSnapshot {
    pub current_selection: usize,
    pub option_count: usize,
    pub narrowed_option_count: usize,
    pub show_action_name: bool,
    pub cancellable: bool,
    pub max_line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct DebugSingleSvgSnapshot {
    pub instance_scale: [f32; 2],
}

pub struct ModelRenderBatch<'a> {
    pub surface_instances: Vec<&'a VectorInstances<String>>,
    pub vector_instances: Vec<&'a VectorInstances<String>>,
    pub glyph_instances: Vec<&'a GlyphInstances>,
    /// バッチ内の各インスタンスの alpha に掛ける不透明度。
    pub opacity: f32,
}

fn short_type_name<T: ?Sized>() -> &'static str {
    std::any::type_name::<T>()
        .rsplit("::")
        .next()
        .unwrap_or(std::any::type_name::<T>())
}

fn project_model_quad(
    camera: &Camera,
    position: [f32; 3],
    rotation: [f32; 4],
    current_bound: [f32; 2],
) -> ([f32; 2], [[f32; 2]; 4]) {
    let position = Vec3::from_array(position);
    let rotation = Quat::from_array(rotation);
    let transform = Mat4::from_translation(position) * Mat4::from_quat(rotation);
    let view_projection_matrix = camera.build_view_projection_matrix();

    let project = |point: Vec3| {
        let clip = view_projection_matrix * transform * point.extend(1.0);
        [clip.x / clip.w, clip.y / clip.w]
    };

    let [width, height] = current_bound;
    let half_width = width / 2.0;
    let half_height = height / 2.0;
    let center = project(Vec3::ZERO);
    let quad = [
        project(Vec3::new(-half_width, half_height, 0.0)),
        project(Vec3::new(half_width, half_height, 0.0)),
        project(Vec3::new(half_width, -half_height, 0.0)),
        project(Vec3::new(-half_width, -half_height, 0.0)),
    ];
    (center, quad)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextEditControls {
    pub direction: Direction,
    pub font_size: f32,
    pub glyph_width: f32,
    pub line_spacing: f32,
}

pub trait Model {
    fn text_edit_controls(&self) -> Option<TextEditControls> {
        None
    }
    // モデルの位置を設定する
    fn set_position(&mut self, position: Vec3);
    // モデルの位置を返す
    fn position(&self) -> Vec3;
    // モデルの最終的な位置を返す(アニメーション中はアニメーション後の位置)
    fn last_position(&self) -> Vec3;
    // position はモデルの中心位置を指すのに対し、focus_position はモデル中、カメラがフォーカスすべき位置を返す
    fn focus_position(&self) -> Vec3;
    /// 入力中のキャレットを囲む領域を返す。
    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        None
    }
    // モデルの回転を設定する
    fn set_rotation(&mut self, rotation: Quat);
    // モデルの回転を返す
    fn rotation(&self) -> Quat;
    // モデルの縦横の長さを返す
    fn bound(&self) -> (f32, f32);
    fn surface_instances(&self) -> Vec<&VectorInstances<String>> {
        vec![]
    }
    fn set_surface_style(&mut self, _surface_style: ModelSurfaceStyle) {}
    fn surface_style(&self) -> ModelSurfaceStyle {
        ModelSurfaceStyle::None
    }
    fn glyph_instances(&self) -> Vec<&GlyphInstances>;
    fn vector_instances(&self) -> Vec<&VectorInstances<String>>;
    fn update(&mut self, context: &UiContext);
    fn editor_operation(&mut self, op: &EditorOperation);
    fn model_operation(&mut self, op: &ModelOperation) -> ModelOperationResult;
    fn click_target(&mut self, _query: &ClickQuery) -> Option<ClickTarget<'_>> {
        None
    }
    /// 項目領域内のポインタが指す論理行を返す。領域外では None。
    fn pointer_row(&self, _query: &ClickQuery) -> Option<usize> {
        None
    }
    /// ホバーによって選択が変わった場合は true。
    fn pointer_hover(&mut self, _query: &ClickQuery) -> bool {
        false
    }
    fn to_string(&self) -> String;
    //fn model_mode(&self) -> ModelMode;
    fn in_animation(&self) -> bool;
    fn set_border(&mut self, border: ModelBorder);
    fn border(&self) -> ModelBorder;
    fn set_easing_preset(&mut self, preset: CharEasingsPreset);
    fn debug_node(&self, camera: &Camera) -> DebugModelNode {
        let position = self.position().to_array();
        let last_position = self.last_position().to_array();
        let focus_position = self.focus_position().to_array();
        let rotation = self.rotation().to_array();
        let bound: [f32; 2] = self.bound().into();
        DebugModelNode::new(
            short_type_name::<Self>(),
            self.border(),
            position,
            last_position,
            focus_position,
            rotation,
            bound,
            bound,
            self.in_animation(),
            vec![],
            DebugModelDetails::None,
            camera,
        )
    }
}

pub enum ModelOperation {
    ChangeDirection(Option<Direction>),
    IncreaseFontSize,
    DecreaseFontSize,
    // 行間を増加させる
    IncreaseRowInterval,
    // 行間を減少させる
    DecreaseRowInterval,
    // 行間の大きさを増加させる
    IncreaseRowScale,
    // 行間の大きさを減少させる
    DecreaseRowScale,
    // 文字間を増加させる
    IncreaseColInterval,
    // 文字間を減少させる
    DecreaseColInterval,
    // 文字間の大きさを増加させる
    IncreaseColScale,
    // 文字間の大きさを減少させる
    DecreaseColScale,
    // 文章の最小サイズを切り替える
    ToggleMinBound,
    // Copy Display String
    CopyDisplayString(Arc<dyn CharWidthResolver>, fn(String)),
    // サイケデリックモードを切り替える(実験的なお遊び機能)
    TogglePsychedelic,
    // Click
    MoveToClick(BufferChar),
    MarkAndClick(f32, f32, Mat4),
    SetModelBorder(ModelBorder),
    SetMaxCol(usize),
    IncreaseMaxCol,
    DecreaseMaxCol,
    // WONTFIX 物理行の先頭と末尾に移動する処理は一般的なテキストエディタの処理は複雑なので今は実装しない。
    //MovePhysicalHead(Arc<dyn CharWidthResolver>),
    //MovePhysicalLast(Arc<dyn CharWidthResolver>),
    MovePhysicalPrevious(Arc<dyn CharWidthResolver>),
    MovePhysicalNext(Arc<dyn CharWidthResolver>),
    ToggleHighlightMode,
    SetHighlightMode(HighlightMode),
    // IME のプレエディット（未確定文字列）をモデルへ設定/解除する
    // None で解除、Some((value, selection)) で設定
    SetPreedit(Option<(String, Option<(usize, usize)>)>),
}

#[derive(PartialEq)]
pub enum ModelOperationResult {
    NoCare,
    RequireReLayout,
    // モデルの外形が変わったので、レイアウトし直したうえでモデル全体が画面に収まるようカメラを合わせ直す
    RequireReLayoutAndFit,
}

// モデルが持つ属性をまとめたもの
pub struct ModelAttributes {
    pub center: Vec2,
    // モデルの world 空間上の位置
    pub position: Vec3,
    // モデルの world 空間上の回転(向き)
    pub rotation: Quat,
    // モデルの world 空間上の拡大率(x, y)
    pub world_scale: [f32; 2],
}
