use font_rasterizer::context::WindowSize;
use glam::{
    Mat4, Quat, Vec3,
    camera::rh::{
        proj::directx::{orthographic, perspective},
        view::look_at_mat4,
    },
};

use crate::{easing_value::EasingPointN, layout_engine::Model};

#[rustfmt::skip]
const OPENGL_TO_WGPU_MATRIX: Mat4 = Mat4::from_cols_array(&[
    1.0, 0.0, 0.0, 0.0,
    0.0, 1.0, 0.0, 0.0,
    0.0, 0.0, 0.5, 0.0,
    0.0, 0.0, 0.5, 1.0,
]);

pub struct Camera {
    eye: EasingPointN<3>,
    target: EasingPointN<3>,
    up: EasingPointN<3>,
    aspect: f32,
    fovy: f32,
    znear: f32,
    zfar: f32,
    eye_quaternion: Option<Quat>,
}

impl Camera {
    pub fn basic(window_size: WindowSize) -> Self {
        let Vec3 { x, y, z } = Vec3::Y;
        Self::new(
            [0.0, 0.0, 1.0].into(),
            [0.0, 0.0, 0.0].into(),
            [x, y, z].into(),
            window_size.aspect(),
            // fovy は視野角。ここでは45度を指定
            45.0,
            0.1,
            1000.0,
        )
    }

    pub fn new(
        eye: EasingPointN<3>,    // 視点の位置
        target: EasingPointN<3>, // ターゲットの位置
        up: EasingPointN<3>,     // 上を指す単位行列 (x:0, y:1, z:0)
        aspect: f32,
        fovy: f32,
        znear: f32,
        zfar: f32,
    ) -> Self {
        Self {
            eye,
            target,
            up,
            aspect,
            fovy,
            znear,
            zfar,
            eye_quaternion: None,
        }
    }

    fn build_view_matrix(&self) -> Mat4 {
        let view = look_at_mat4(
            self.eye.current().into(),
            self.target.current().into(),
            self.up.current().into(),
        );
        if let Some(eye_quaternion) = self.eye_quaternion {
            Mat4::from_quat(eye_quaternion) * view
        } else {
            view
        }
    }

    pub fn build_view_projection_matrix(&self) -> Mat4 {
        let view = self.build_view_matrix();
        let proj = perspective(self.fovy.to_radians(), self.aspect, self.znear, self.zfar);
        OPENGL_TO_WGPU_MATRIX * proj * view
    }

    // カメラの位置に依存しない平行投影を作る
    pub fn build_default_view_projection_matrix(&self) -> Mat4 {
        let default_view = look_at_mat4((0.0, 0.0, 1.0).into(), (0.0, 0.0, 0.0).into(), Vec3::Y);
        let proj = orthographic(-self.aspect, self.aspect, -1.0, 1.0, self.znear, self.zfar);
        OPENGL_TO_WGPU_MATRIX * proj * default_view
    }

    pub fn aspect(&self) -> f32 {
        self.aspect
    }

    // ワールド座標の点を、カメラの視線方向に沿った奥行きに変換する。
    // 値が大きいほどカメラから見て奥にある。
    pub fn view_depth_fn(&self) -> impl Fn(Vec3) -> f32 {
        let view = self.build_view_matrix();
        // 右手系のビュー空間ではカメラは -Z 方向を向いている
        move |point| -view.transform_point3(point).z
    }

    pub(crate) fn target_and_eye(&self) -> ([f32; 3], [f32; 3]) {
        (self.target.last(), self.eye.last())
    }

    pub(crate) fn up_direction(&self) -> Vec3 {
        let view_direction =
            (Vec3::from_array(self.target.last()) - Vec3::from_array(self.eye.last())).normalize();
        let right = view_direction
            .cross(Vec3::from_array(self.up.last()))
            .normalize();
        right.cross(view_direction)
    }
}

#[derive(PartialEq)]
pub enum CameraOperation {
    Up,
    Down,
    Left,
    Right,
    Forward,
    Backward,
    CangeTarget(Vec3),
    CangeTargetAndEye(Vec3, Vec3),
    UpdateEyeQuaternion(Option<Quat>),
    None,
}

#[derive(Clone, Copy)]
pub(crate) struct CameraTilt {
    view_direction: Vec3,
    up: Vec3,
}

impl CameraTilt {
    pub(crate) fn relative_to(camera: &Camera, model_rotation: Quat) -> Self {
        let inverse_rotation = model_rotation.inverse();
        let view_direction =
            Vec3::from_array(camera.target.last()) - Vec3::from_array(camera.eye.last());
        Self {
            view_direction: inverse_rotation * view_direction.normalize(),
            up: inverse_rotation * camera.up_direction(),
        }
    }

    fn in_world(&self, model_rotation: Quat) -> (Vec3, Vec3) {
        (
            model_rotation * self.view_direction,
            model_rotation * self.up,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CameraAdjustment {
    // モデルの縦横が画面内に収まるようにする
    FitBoth,
    // モデルの横が画面内に収まるようにする
    FitWidth,
    // モデルの縦が画面内に収まるようにする
    FitHeight,
    // モデルの全体が画面内に収まるようにする
    FitBothAndCentering,
    // 何もしない
    NoCare,
}

pub struct CameraController {
    speed: f32,
    is_up_pressed: bool,
    is_down_pressed: bool,
    is_forward_pressed: bool,
    is_backward_pressed: bool,
    is_left_pressed: bool,
    is_right_pressed: bool,
    next_target: Option<Vec3>,
    next_eye: Option<Vec3>,
    next_eye_quaternion: Option<Quat>,
}

impl CameraController {
    pub fn new(speed: f32) -> Self {
        Self {
            speed,
            is_up_pressed: false,
            is_down_pressed: false,
            is_forward_pressed: false,
            is_backward_pressed: false,
            is_left_pressed: false,
            is_right_pressed: false,
            next_target: None,
            next_eye: None,
            next_eye_quaternion: None,
        }
    }

    pub fn process(&mut self, op: &CameraOperation) {
        match op {
            CameraOperation::Up => self.is_up_pressed = true,
            CameraOperation::Down => self.is_down_pressed = true,
            CameraOperation::Right => self.is_right_pressed = true,
            CameraOperation::Left => self.is_left_pressed = true,
            CameraOperation::Forward => self.is_forward_pressed = true,
            CameraOperation::Backward => self.is_backward_pressed = true,
            CameraOperation::CangeTarget(next_target) => self.next_target = Some(*next_target),
            CameraOperation::CangeTargetAndEye(next_target, next_eye) => {
                self.next_target = Some(*next_target);
                self.next_eye = Some(*next_eye);
            }
            CameraOperation::None => {}
            CameraOperation::UpdateEyeQuaternion(q) => {
                self.next_eye_quaternion = *q;
            }
        }
    }

    pub fn reset_state(&mut self) {
        self.is_up_pressed = false;
        self.is_down_pressed = false;
        self.is_forward_pressed = false;
        self.is_backward_pressed = false;
        self.is_left_pressed = false;
        self.is_right_pressed = false;
        self.next_eye = None;
        self.next_target = None;
    }

    pub fn update_camera_aspect(&self, camera: &mut Camera, window_size: WindowSize) {
        camera.aspect = window_size.aspect();
    }

    pub fn update_eye_quatanion(&self, camera: &mut Camera, eye_quaternion: Option<Quat>) {
        camera.eye_quaternion = eye_quaternion;
    }

    pub fn update_camera(&self, camera: &mut Camera) {
        let current_up: Vec3 = camera.up.current().into();

        camera.eye_quaternion = self.next_eye_quaternion;
        if let Some(next_target) = self.next_target {
            camera.target.update(next_target.into());
        }
        if let Some(next_eye) = self.next_eye {
            camera.eye.update(next_eye.into());
        }

        let mut current_eye: Vec3 = camera.eye.last().into();
        let current_target: Vec3 = camera.target.last().into();
        // ターゲットからカメラの座標を引く(カメラから見たターゲットの向き)
        let forward = current_target - current_eye;
        // 向きに対する単位行列
        let forward_norm = forward.normalize();
        // 向きへの距離
        let forward_mag = forward.length();

        if self.is_forward_pressed {
            // TODO: 追い越さないようにスピードより距離が近いときは距離に応じたスピードにする
            let speed = if forward_mag > self.speed {
                self.speed
            } else {
                forward_mag / 3.0
            };
            // カメラの位置に向きの単位行列 * 速度分足加える(近づく)
            current_eye += forward_norm * speed;
        }
        if self.is_backward_pressed {
            // カメラの位置に向きの単位行列 * 速度分足引く(離れる)
            current_eye -= forward_norm * self.speed;
        }

        let right = forward_norm.cross(current_up); // ターゲットへの単位行列と縦軸との外積をとる

        // なぜ再定義が必要？
        let forward = current_target - current_eye;
        let forward_mag = forward.length();

        if self.is_right_pressed {
            // ターゲットから、カメラのほうの少し右を見る単位行列を作り、それに元の距離をかける
            current_eye = current_target - (forward + right * self.speed).normalize() * forward_mag;
        }
        if self.is_left_pressed {
            current_eye = current_target - (forward - right * self.speed).normalize() * forward_mag;
        }

        if self.is_up_pressed {
            current_eye += current_up * self.speed;
        }
        if self.is_down_pressed {
            current_eye -= current_up * self.speed;
        }
        camera.eye.update(current_eye.into());
    }

    pub fn look_at(&self, camera: &mut Camera, target: &dyn Model, adjustment: CameraAdjustment) {
        self.look_at_with_tilt(camera, target, adjustment, None);
    }

    pub(crate) fn look_at_with_tilt(
        &self,
        camera: &mut Camera,
        target: &dyn Model,
        adjustment: CameraAdjustment,
        tilt: Option<CameraTilt>,
    ) {
        self.look_at_geometry(
            camera,
            target.bound(),
            target.bound(),
            target.last_position(),
            target.focus_position(),
            target.rotation(),
            adjustment,
            tilt,
        );
    }

    // fit_bound は倍率の計算に、bound と last_position は画面端に残す範囲の計算に使う
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn look_at_geometry(
        &self,
        camera: &mut Camera,
        fit_bound: (f32, f32),
        bound: (f32, f32),
        last_position: Vec3,
        focus_position: Vec3,
        rotation: Quat,
        adjustment: CameraAdjustment,
        tilt: Option<CameraTilt>,
    ) {
        let forward_mag = {
            let forward = Vec3::from(camera.target.last()) - Vec3::from(camera.eye.last());
            // 向きへの距離
            forward.length()
        };
        let normal = Vec3::Z;

        // aspect は width / height
        let (w, h) = bound;
        let (fit_w, fit_h) = fit_bound;
        let tan_half_fovy = (camera.fovy.to_radians() / 2.0).tan() * 0.9;
        let aspect = camera.aspect.max(f32::EPSILON);
        let size = match adjustment {
            // w と h のうち大きい方を使う
            CameraAdjustment::FitBoth | CameraAdjustment::FitBothAndCentering => {
                if fit_w / aspect > fit_h {
                    (fit_w / 2.0) / tan_half_fovy / aspect
                } else {
                    (fit_h / 2.0) / tan_half_fovy
                }
            }
            CameraAdjustment::FitWidth => (fit_w / 2.0) / tan_half_fovy / aspect,
            CameraAdjustment::FitHeight => (fit_h / 2.0) / tan_half_fovy,
            CameraAdjustment::NoCare => forward_mag,
        };

        let mut target_position: Vec3 = {
            // A-2改善: X/Y軸ごとに連続補間しつつ、可能なら片側エッジを画面内に残す。
            let visible_half_height = size * tan_half_fovy;
            let visible_half_width = visible_half_height * aspect;
            let width_fit_ratio =
                (visible_half_width / (w / 2.0).max(f32::EPSILON)).clamp(0.0, 1.0);
            let height_fit_ratio =
                (visible_half_height / (h / 2.0).max(f32::EPSILON)).clamp(0.0, 1.0);

            let calc_axis = |position_axis: f32,
                             focus_axis: f32,
                             half_bound: f32,
                             visible_half: f32,
                             fit_ratio: f32|
             -> (f32, f32) {
                if fit_ratio >= 1.0 || half_bound <= f32::EPSILON {
                    return (position_axis, 0.0);
                }

                let overflow_weight = 1.0 - fit_ratio;
                let blended = position_axis + (focus_axis - position_axis) * overflow_weight;

                let left_edge = position_axis - half_bound;
                let right_edge = position_axis + half_bound;
                let left_anchor = left_edge + visible_half;
                let right_anchor = right_edge - visible_half;

                let can_include_left = (focus_axis - left_anchor).abs() <= visible_half;
                let can_include_right = (focus_axis - right_anchor).abs() <= visible_half;

                let boundary_anchor = if focus_axis >= position_axis {
                    if can_include_right {
                        right_anchor
                    } else if can_include_left {
                        left_anchor
                    } else {
                        focus_axis
                    }
                } else if can_include_left {
                    left_anchor
                } else if can_include_right {
                    right_anchor
                } else {
                    focus_axis
                };

                let mut axis = blended + (boundary_anchor - blended) * overflow_weight;

                // focus は常に画面内に含める。
                let focus_min = focus_axis - visible_half;
                let focus_max = focus_axis + visible_half;
                axis = axis.clamp(focus_min.min(focus_max), focus_min.max(focus_max));

                // 位置はpositionとfocusの間を連続的に遷移させる。
                let between_min = position_axis.min(focus_axis);
                let between_max = position_axis.max(focus_axis);
                axis = axis.clamp(between_min, between_max);

                (axis, overflow_weight)
            };

            let (x, focus_weight_x) = calc_axis(
                last_position.x,
                focus_position.x,
                w / 2.0,
                visible_half_width,
                width_fit_ratio,
            );
            let (y, focus_weight_y) = calc_axis(
                last_position.y,
                focus_position.y,
                h / 2.0,
                visible_half_height,
                height_fit_ratio,
            );
            let focus_weight_z = focus_weight_x.max(focus_weight_y);

            Vec3::new(
                x,
                y,
                last_position.z + (focus_position.z - last_position.z) * focus_weight_z,
            )
        };

        let (view_direction, up) = tilt
            .map(|tilt| tilt.in_world(rotation))
            .unwrap_or((rotation * -normal, rotation * Vec3::Y));
        let view_direction = view_direction.normalize();
        let camera_right = view_direction.cross(up).normalize();
        let camera_up = camera_right.cross(view_direction);
        let focus_offset = focus_position - target_position;
        let focus_depth_offset = focus_offset.dot(view_direction);
        let camera_distance = size.max(camera.znear + 0.01 - focus_depth_offset);
        let focus_depth = camera_distance + focus_depth_offset;
        let visible_half_height = focus_depth * tan_half_fovy;
        let visible_half_width = visible_half_height * aspect;
        let horizontal_offset = focus_offset.dot(camera_right);
        let vertical_offset = focus_offset.dot(camera_up);
        target_position += camera_right
            * if horizontal_offset > visible_half_width {
                horizontal_offset - visible_half_width
            } else if horizontal_offset < -visible_half_width {
                horizontal_offset + visible_half_width
            } else {
                0.0
            };
        target_position += camera_up
            * if vertical_offset > visible_half_height {
                vertical_offset - visible_half_height
            } else if vertical_offset < -visible_half_height {
                vertical_offset + visible_half_height
            } else {
                0.0
            };
        let camera_position = target_position - view_direction * camera_distance;

        camera.up.update(camera_up.into());
        camera.target.update(target_position.into());
        camera.eye.update(camera_position.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilted_camera_keeps_focus_inside_the_view() {
        let mut camera = Camera::new(
            [20.0, 0.0, 0.0].into(),
            [0.0, 0.0, 0.0].into(),
            [0.0, 1.0, 0.0].into(),
            4.0 / 3.0,
            45.0,
            0.1,
            1000.0,
        );
        let controller = CameraController::new(5.0);
        let focus = Vec3::new(0.0, 40.0, 0.0);
        let tilt = CameraTilt::relative_to(&camera, Quat::IDENTITY);

        controller.look_at_geometry(
            &mut camera,
            (10.0, 10.0),
            (100.0, 100.0),
            Vec3::ZERO,
            focus,
            Quat::IDENTITY,
            CameraAdjustment::NoCare,
            Some(tilt),
        );

        let (target, eye) = camera.target_and_eye();
        let settled_camera = Camera::new(
            eye.into(),
            target.into(),
            camera.up_direction().to_array().into(),
            camera.aspect(),
            camera.fovy,
            camera.znear,
            camera.zfar,
        );
        let clip = settled_camera.build_view_projection_matrix() * focus.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        assert!(ndc.x.abs() <= 0.901, "horizontal position: {ndc:?}");
        assert!(ndc.y.abs() <= 0.901, "vertical position: {ndc:?}");
        assert!(clip.w > camera.znear);
    }

    #[test]
    fn view_depth_uses_view_direction_not_euclidean_distance() {
        let camera = Camera::new(
            [0.0, 0.0, 10.0].into(),
            [0.0, 0.0, 0.0].into(),
            [0.0, 1.0, 0.0].into(),
            1.0,
            45.0,
            0.1,
            1000.0,
        );
        let view_depth = camera.view_depth_fn();
        let center = Vec3::new(0.0, 0.0, 0.0);
        // 横に大きくずれているためユークリッド距離では center より遠いが、視線方向では手前にある
        let side_front = Vec3::new(20.0, 0.0, 5.0);
        assert!(side_front.distance(Vec3::new(0.0, 0.0, 10.0)) > 10.0);
        assert!((view_depth(center) - 10.0).abs() < 1e-4);
        assert!((view_depth(side_front) - 5.0).abs() < 1e-4);
    }
}
