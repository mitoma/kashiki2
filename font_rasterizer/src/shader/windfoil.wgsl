// ここはシェーダーで使う便利関数を書くスペース
const PI: f32 = 3.14159265359;
const HALF_PI: f32 = 1.57079632679;
const DOUBLE_PI: f32 = 6.28318530718;

const EASING_LINER: u32 = 0u;
const EASING_SIN: u32 = 1u;
const EASING_QUAD: u32 = 2u;
const EASING_CUBIC: u32 = 3u;
const EASING_QUART: u32 = 4u;
const EASING_QUINT: u32 = 5u;
const EASING_EXPO: u32 = 6u;
const EASING_CIRC: u32 = 7u;
const EASING_BACK: u32 = 8u;
const EASING_ELASTIC: u32 = 9u;
const EASING_BOUNCE: u32 = 10u;

const BOUNCE_N1: f32 = 7.5625;
const BOUNCE_D1: f32 = 2.75;
const BACK_C1: f32 = 1.70158;
const BACK_C3: f32 = 2.70158;
const EXPO: f32 = 2.09439510239;

/// value の n ビット目が立っているかどうか調べる
/// n は 0 - 31 の範囲
fn bit_check(value: u32, n: u32) -> bool {
    return (value & (1u << n)) != 0u;
}

/// 0000_0000_0000_0000_0000_0000_0000_0000
/// u32 から一部の値を数値として取ってくる
/// upper 
fn bit_range(value: u32, upper: u32, lower: u32) -> u32 {
    let left_shift = 31u - upper;
    let right_shift = left_shift + lower;
    return (value << left_shift) >> right_shift;
}

// easing function
fn internal_easing_func(value: f32, easing_type: u32) -> f32 {
    if easing_type == EASING_LINER {
        return value;
    } else if easing_type == EASING_SIN {
        return 1f - cos(value * HALF_PI);
    } else if easing_type == EASING_QUAD {
        return value * value;
    } else if easing_type == EASING_CUBIC {
        return value * value * value;
    } else if easing_type == EASING_QUART {
        return value * value * value * value;
    } else if easing_type == EASING_QUINT {
        return value * value * value * value * value;
    } else if easing_type == EASING_EXPO {
        return pow(2f, 10f * value - 10f);
    } else if easing_type == EASING_CIRC {
        return 1f - sqrt(1f - pow(value, 2f));
    } else if easing_type == EASING_BACK {
        return BACK_C3 * value * value * value - BACK_C1 * value * value;
    } else if easing_type == EASING_ELASTIC {
        return -pow(2f, 10f * value - 10f) * sin((value * 10f - 10.75) * EXPO);
    } else if easing_type == EASING_BOUNCE {
        let x = 1f - value;
        if x < 1f / BOUNCE_D1 {
            return 1f - (BOUNCE_N1 * x * x);
        } else if x < 2f / BOUNCE_D1 {
            let x = x - (1.5 / BOUNCE_D1);
            return 1f - (BOUNCE_N1 * x * x + 0.75);
        } else if x < 2.5f / BOUNCE_D1 {
            let x = x - (2.25 / BOUNCE_D1);
            return 1f - (BOUNCE_N1 * x * x + 0.9375);
        } else {
            let x = x - (2.625 / BOUNCE_D1);
            return 1f - (BOUNCE_N1 * x * x + 0.984375);
        }
    }
    // fallback liner
    return value;
}

fn easing_function(value: f32, easing_type: u32, ease_in: bool, ease_out: bool) -> f32 {
    if value <= 0f {
        return 0f;
    } else if value >= 1f {
        return 1f;
    } else if ease_in && ease_out {
        if value < 0.5 {
            return internal_easing_func(value * 2f, easing_type) / 2f;
        } else {
            let value = 1f - ((value - 0.5f) * 2f);
            let result = internal_easing_func(value, easing_type);
            return (1f - result) / 2f + 0.5f;
        }
    } else if ease_in {
        return internal_easing_func(value, easing_type);
    } else if ease_out {
        return 1f - internal_easing_func(1f - value, easing_type);
    } else {
        return value;
    }
}

// Vertex shader
struct Uniforms {
    u_view_proj: mat4x4<f32>,
    u_default_view_proj: mat4x4<f32>,
    u_time: u32,
    u_width: u32,
    u_antialiasing: u32,
    u_height: u32,
};

@group(0) @binding(0)
var<uniform> u_buffer: Uniforms;

struct InstancesInput {
    @location(5) model_matrix_0: vec4<f32>,
    @location(6) model_matrix_1: vec4<f32>,
    @location(7) model_matrix_2: vec4<f32>,
    @location(8) model_matrix_3: vec4<f32>,
    @location(9) color: vec4<f32>,
    @location(10) motion: u32,
    @location(11) start_time: u32,
    @location(12) gain: f32,
    @location(13) duration: u32,
};

/// 時間と gain から決まる変形量。距離依存の係数を掛ける前の値を返す。
fn motion_amount(instances: InstancesInput) -> f32 {
    let motion = instances.motion;
    let ease_in = bit_check(motion, 30u);
    let ease_out = bit_check(motion, 29u);
    let is_loop = bit_check(motion, 28u);
    let to_current = bit_check(motion, 27u);
    let turn_back = bit_check(motion, 26u);
    let easing_type = bit_range(motion, 19u, 16u);
    let duration = instances.duration;

    var v = 0f;
    var easing_position = u_buffer.u_time - instances.start_time;
    let harf_duration = duration / 2u;
    if is_loop {
        easing_position = easing_position % duration;
    }
    if turn_back {
        if easing_position > duration {
            easing_position = 0u;
        } else if easing_position <= harf_duration {
            easing_position = easing_position * 2u;
        } else {
            easing_position = duration - ((easing_position - harf_duration) * 2u);
        }
    }

    if easing_position <= 0u {
        v = 0f;
    } else if easing_position >= duration {
        v = 1f;
    } else {
        v = f32(easing_position) / f32(duration);
    }

    if to_current {
        // to_current が true の場合は動作が収束の方向に向かう
        return easing_function(1f - v, easing_type, ease_out, ease_in) * instances.gain;
    }
    return easing_function(v, easing_type, ease_in, ease_out) * instances.gain;
}

fn motion_matrix(instances: InstancesInput) -> mat4x4<f32> {
    let instance_matrix = mat4x4<f32>(
        instances.model_matrix_0,
        instances.model_matrix_1,
        instances.model_matrix_2,
        instances.model_matrix_3,
    );
    if bit_check(instances.motion, 20u) {
        return u_buffer.u_default_view_proj * instance_matrix;
    }
    return u_buffer.u_view_proj * instance_matrix;
}

/// 距離依存の係数と、その局所座標による偏微分を (値, d/dx, d/dy) で返す。
fn distance_factor(position: vec2<f32>, motion: u32) -> vec3<f32> {
    var factor = vec3<f32>(1.0, 0.0, 0.0);
    if bit_check(motion, 25u) {
        factor = vec3<f32>(factor.x * position.x, factor.y * position.x + factor.x, factor.z * position.x);
    }
    if bit_check(motion, 24u) {
        factor = vec3<f32>(factor.x * position.y, factor.y * position.y, factor.z * position.y + factor.x);
    }
    if bit_check(motion, 23u) {
        let radius = length(position);
        let gradient = select(vec2<f32>(0.0), position / radius, radius > 0.0);
        factor = vec3<f32>(factor.x * radius, factor.y * radius + factor.x * gradient.x,
            factor.z * radius + factor.x * gradient.y);
    }
    return factor;
}

fn signed_flag(motion: u32, plus: u32) -> f32 {
    return f32(bit_check(motion, plus)) - f32(bit_check(motion, plus + 1u));
}

/// 同じ軸に正負両方の回転が指定された場合は負方向を優先する。
fn rotation_sign(motion: u32, plus: u32) -> f32 {
    if bit_check(motion, plus + 1u) { return -1.0; }
    return f32(bit_check(motion, plus));
}

fn rotation_axis(motion: u32) -> vec3<f32> {
    return vec3<f32>(rotation_sign(motion, 6u), rotation_sign(motion, 8u), rotation_sign(motion, 10u));
}

fn rodrigues(value: vec3<f32>, axis: vec3<f32>, sine: f32, cosine: f32) -> vec3<f32> {
    return value * cosine + cross(axis, value) * sine + axis * dot(axis, value) * (1.0 - cosine);
}

/// モーション適用後のモデル座標と、その局所座標による偏微分。
struct Deformed {
    point: vec3<f32>,
    dx: vec3<f32>,
    dy: vec3<f32>,
};

fn deform(position: vec2<f32>, motion: u32, amount: f32) -> Deformed {
    let factor = distance_factor(position, motion) * amount;
    let gain = factor.x;
    let translation = vec3<f32>(signed_flag(motion, 0u), signed_flag(motion, 2u), signed_flag(motion, 4u));
    let stretch = vec2<f32>(signed_flag(motion, 12u), signed_flag(motion, 14u));
    var result: Deformed;
    result.point = vec3<f32>(position * (1.0 + stretch * gain), 0.0) + translation * gain;
    result.dx = vec3<f32>(1.0 + stretch.x * (gain + factor.y * position.x),
        stretch.y * factor.y * position.y, 0.0) + translation * factor.y;
    result.dy = vec3<f32>(stretch.x * factor.z * position.x,
        1.0 + stretch.y * (gain + factor.z * position.y), 0.0) + translation * factor.z;
    let axis = rotation_axis(motion);
    if any(axis != vec3<f32>(0.0)) {
        let unit = normalize(axis);
        let angle = gain * DOUBLE_PI;
        let sine = sin(angle);
        let cosine = cos(angle);
        let point = result.point;
        // 回転角も位置に依存するため、回転方向の接ベクトルを連鎖律で加える。
        let tangent = -point * sine + cross(unit, point) * cosine + unit * dot(unit, point) * sine;
        result.point = rodrigues(point, unit, sine, cosine);
        result.dx = rodrigues(result.dx, unit, sine, cosine) + tangent * (DOUBLE_PI * factor.y);
        result.dy = rodrigues(result.dy, unit, sine, cosine) + tangent * (DOUBLE_PI * factor.z);
    }
    return result;
}

fn deformed_clip(position: vec2<f32>, matrix: mat4x4<f32>, motion: u32, amount: f32) -> vec4<f32> {
    return matrix * vec4<f32>(deform(position, motion, amount).point, 1.0);
}

/// 局所座標に対して非線形な変形かどうか。
/// X または Y の距離だけを使う平行移動はアフィン写像なので、ホモグラフィで厳密に描ける。
fn needs_warp(motion: u32, amount: f32) -> bool {
    let distance = bit_range(motion, 25u, 23u);
    if distance == 0u || amount == 0.0 { return false; }
    let affine = (distance == 4u || distance == 2u) && bit_range(motion, 15u, 6u) == 0u;
    return !affine;
}

struct WindfoilHeader {
    bounds: vec4<f32>,
    band_count: u32,
    band_height: f32,
    inverse_height: f32,
    padding: u32,
};

@group(1) @binding(0) var<storage, read> path_points: array<vec2<f32>>;
@group(1) @binding(1) var<storage, read> path_rows: array<vec2<u32>>;
@group(1) @binding(2) var<uniform> path_header: WindfoilHeader;

struct WindfoilOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) @interpolate(flat) matrix_0: vec4<f32>,
    @location(2) @interpolate(flat) matrix_1: vec4<f32>,
    @location(3) @interpolate(flat) matrix_2: vec4<f32>,
    @location(4) @interpolate(flat) matrix_3: vec4<f32>,
    @location(5) @interpolate(flat) motion: u32,
    @location(6) @interpolate(flat) amount: f32,
    // 逆写像の継続段数。0 の場合は inverse_* のホモグラフィだけで局所座標へ戻せる。
    @location(7) @interpolate(flat) warp_stages: u32,
    @location(8) @interpolate(flat) inverse_0: vec3<f32>,
    @location(9) @interpolate(flat) inverse_1: vec3<f32>,
    @location(10) @interpolate(flat) inverse_2: vec3<f32>,
};

/// 変形量を 0 から少しずつ増やしながら逆写像を追うための段数。
/// 1 段あたりの変形が小さいほど Newton 法が別の解へ飛びにくい。
fn warp_stage_count(motion: u32, amount: f32) -> u32 {
    let bounds = path_header.bounds;
    let extent = max(abs(bounds.xy), abs(bounds.zw));
    var strain = abs(amount);
    if bit_check(motion, 25u) { strain *= extent.x; }
    if bit_check(motion, 24u) { strain *= extent.y; }
    if bit_check(motion, 23u) { strain *= length(extent); }
    if any(rotation_axis(motion) != vec3<f32>(0.0)) { strain *= DOUBLE_PI; }
    return clamp(u32(ceil(strain / WARP_STAGE_STRAIN)), 1u, WARP_MAX_STAGES);
}

const WARP_STAGE_STRAIN: f32 = 0.3;
const WARP_MAX_STAGES: u32 = 16u;
const WARP_GRID: u32 = 12u;

struct ProjectedBounds {
    lower: vec2<f32>,
    upper: vec2<f32>,
};

fn clipped_edge_bounds(first: vec4<f32>, last: vec4<f32>, previous: ProjectedBounds) -> ProjectedBounds {
    var bounds = previous;
    if first.w > 0.0 && first.z >= 0.0 && first.z <= first.w {
        bounds.lower = min(bounds.lower, first.xy / first.w);
        bounds.upper = max(bounds.upper, first.xy / first.w);
    }
    let distances_first = vec2<f32>(first.z, first.w - first.z);
    let distances_last = vec2<f32>(last.z, last.w - last.z);
    for (var plane = 0u; plane < 2u; plane += 1u) {
        if (distances_first[plane] < 0.0) == (distances_last[plane] < 0.0) { continue; }
        let parameter = distances_first[plane] / (distances_first[plane] - distances_last[plane]);
        let clipped = mix(first, last, parameter);
        let other_distance = mix(distances_first[1u - plane], distances_last[1u - plane], parameter);
        if clipped.w > 0.0 && other_distance >= 0.0 {
            bounds.lower = min(bounds.lower, clipped.xy / clipped.w);
            bounds.upper = max(bounds.upper, clipped.xy / clipped.w);
        }
    }
    return bounds;
}

/// 連続する 3 格子点の間で曲線が膨らむ分を、その 3 点の周りだけに余白として加える。
/// 中央の点が両端を結ぶ弦から離れている距離を膨らみの目安にする。滑らかな曲線なら 1 区間での膨らみはその 1/4 程度なので、余白は十分に大きい。
/// 直線は透視投影しても直線なので、カメラに近く格子辺が長く写るだけでは余白は増えない。
/// 余白を全体に加えると、画面外へ大きく写る点のずれで矩形が画面全体へ広がるため局所に留める。
fn bulged_bounds(first: vec4<f32>, middle: vec4<f32>, last: vec4<f32>, previous: ProjectedBounds) -> ProjectedBounds {
    if first.w <= 0.0 || middle.w <= 0.0 || last.w <= 0.0 { return previous; }
    let start = first.xy / first.w;
    let center = middle.xy / middle.w;
    let end = last.xy / last.w;
    let offset = center - start;
    let chord = end - start;
    let chord_length = length(chord);
    let deviation = select(length(offset), abs(chord.x * offset.y - chord.y * offset.x) / chord_length, chord_length >= 1e-12);
    var bounds = previous;
    bounds.lower = min(bounds.lower, min(min(start, center), end) - deviation);
    bounds.upper = max(bounds.upper, max(max(start, center), end) + deviation);
    return bounds;
}

/// 変形後のグリフが画面上で占める範囲を、局所座標の格子を変形して求める。
fn warped_bounds(matrix: mat4x4<f32>, motion: u32, amount: f32) -> ProjectedBounds {
    let local_bounds = path_header.bounds;
    var bounds = ProjectedBounds(vec2<f32>(1e30), vec2<f32>(-1e30));
    var previous_row: array<vec4<f32>, 13>;
    var second_row: array<vec4<f32>, 13>;
    for (var row = 0u; row <= WARP_GRID; row += 1u) {
        var left = vec4<f32>(0.0);
        var second_left = vec4<f32>(0.0);
        for (var column = 0u; column <= WARP_GRID; column += 1u) {
            let position = mix(local_bounds.xy, local_bounds.zw, vec2<f32>(f32(column), f32(row)) / f32(WARP_GRID));
            let clip = deformed_clip(position, matrix, motion, amount);
            let horizontal = select(clip, left, column > 0u);
            let vertical = select(clip, previous_row[column], row > 0u);
            bounds = clipped_edge_bounds(clip, horizontal, bounds);
            bounds = clipped_edge_bounds(clip, vertical, bounds);
            if column > 1u { bounds = bulged_bounds(second_left, left, clip, bounds); }
            if row > 1u { bounds = bulged_bounds(second_row[column], previous_row[column], clip, bounds); }
            second_row[column] = previous_row[column];
            previous_row[column] = clip;
            second_left = left;
            left = clip;
        }
    }
    return bounds;
}

@vertex
fn vs_windfoil(@builtin(vertex_index) vertex: u32, instances: InstancesInput, @location(14) opacity: f32) -> WindfoilOutput {
    let corner = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u));
    var output: WindfoilOutput;
    output.color = vec4<f32>(instances.color.rgb, instances.color.a * opacity);
    let matrix = motion_matrix(instances);
    let motion = instances.motion;
    let amount = motion_amount(instances);
    output.matrix_0 = matrix[0];
    output.matrix_1 = matrix[1];
    output.matrix_2 = matrix[2];
    output.matrix_3 = matrix[3];
    output.motion = motion;
    output.amount = amount;
    output.warp_stages = 0u;
    output.position = vec4<f32>(2.0, 2.0, 0.0, 1.0);
    let padding = 2.0 / vec2<f32>(f32(u_buffer.u_width), f32(u_buffer.u_height));
    let warped = needs_warp(motion, amount);
    // 非線形変形では変形前の平面のホモグラフィを逆写像の初期値に使う。
    let effective_amount = select(amount, 0.0, warped);
    let origin = deformed_clip(vec2<f32>(0.0), matrix, motion, effective_amount);
    let horizontal = deformed_clip(vec2<f32>(1.0, 0.0), matrix, motion, effective_amount) - origin;
    let vertical = deformed_clip(vec2<f32>(0.0, 1.0), matrix, motion, effective_amount) - origin;
    output.inverse_0 = cross(vertical.xyw, origin.xyw);
    output.inverse_1 = cross(origin.xyw, horizontal.xyw);
    output.inverse_2 = cross(horizontal.xyw, vertical.xyw);

    if warped {
        output.warp_stages = warp_stage_count(motion, amount);
        let bounds = warped_bounds(matrix, motion, amount);
        let lower = max(bounds.lower - padding, vec2<f32>(-1.0) - padding);
        let upper = min(bounds.upper + padding, vec2<f32>(1.0) + padding);
        if any(upper < lower) { return output; }
        output.position = vec4<f32>(mix(lower, upper, corner), 0.0, 1.0);
        return output;
    }

    let determinant = dot(horizontal.xyw, output.inverse_0);
    if abs(determinant) <= 1e-12 { return output; }

    let bounds = path_header.bounds;
    let corners = array<vec2<f32>, 4>(bounds.xy, vec2<f32>(bounds.z, bounds.y), bounds.zw, vec2<f32>(bounds.x, bounds.w));
    var projected = ProjectedBounds(vec2<f32>(1e30), vec2<f32>(-1e30));
    for (var index = 0u; index < 4u; index += 1u) {
        let first = origin + horizontal * corners[index].x + vertical * corners[index].y;
        let last = origin + horizontal * corners[(index + 1u) % 4u].x + vertical * corners[(index + 1u) % 4u].y;
        projected = clipped_edge_bounds(first, last, projected);
    }
    let lower = max(projected.lower - padding, vec2<f32>(-1.0) - padding);
    let upper = min(projected.upper + padding, vec2<f32>(1.0) + padding);
    if any(upper < lower) { return output; }
    output.position = vec4<f32>(mix(lower, upper, corner), 0.0, 1.0);
    return output;
}

/// 逆写像の Newton 法で使う、変形後の NDC と局所座標に対するヤコビ行列。
struct WarpSample {
    offset: vec2<f32>,
    // naga の HLSL 出力では構造体内の mat2x2 が壊れるため列ベクトルで持つ。
    jacobian_x: vec2<f32>,
    jacobian_y: vec2<f32>,
    visible: bool,
};

fn warp_sample(position: vec2<f32>, target_ndc: vec2<f32>, matrix: mat4x4<f32>, motion: u32, amount: f32) -> WarpSample {
    let deformed = deform(position, motion, amount);
    let clip = matrix * vec4<f32>(deformed.point, 1.0);
    let clip_dx = matrix * vec4<f32>(deformed.dx, 0.0);
    let clip_dy = matrix * vec4<f32>(deformed.dy, 0.0);
    let inverse_w = 1.0 / clip.w;
    let ndc = clip.xy * inverse_w;
    var sample: WarpSample;
    sample.offset = ndc - target_ndc;
    sample.jacobian_x = (clip_dx.xy - ndc * clip_dx.w) * inverse_w;
    sample.jacobian_y = (clip_dy.xy - ndc * clip_dy.w) * inverse_w;
    sample.visible = clip.w > 0.0 && clip.z >= 0.0 && clip.z <= clip.w;
    return sample;
}

fn det_2x2(matrix: mat2x2<f32>) -> f32 {
    return matrix[0].x * matrix[1].y - matrix[1].x * matrix[0].y;
}

fn inverse_2x2(matrix: mat2x2<f32>, determinant: f32) -> mat2x2<f32> {
    return mat2x2<f32>(vec2<f32>(matrix[1].y, -matrix[0].y), vec2<f32>(-matrix[1].x, matrix[0].x)) * (1.0 / determinant);
}

fn newton_step(position: vec2<f32>, target_ndc: vec2<f32>, matrix: mat4x4<f32>, motion: u32, amount: f32, max_step: f32) -> vec2<f32> {
    let sample = warp_sample(position, target_ndc, matrix, motion, amount);
    let jacobian_det = det_2x2(mat2x2<f32>(sample.jacobian_x, sample.jacobian_y));
    if abs(jacobian_det) < 1e-20 { return position; }
    let step = -(inverse_2x2(mat2x2<f32>(sample.jacobian_x, sample.jacobian_y), jacobian_det) * sample.offset);
    let length_step = length(step);
    return position + select(step, step * (max_step / length_step), length_step > max_step);
}

/// ピクセルを変形前の局所座標へ戻して被覆率を求める。
/// 逆写像が求まらないピクセルは折り返し等で対応が曖昧なため塗らない。
fn warped_winding(input: WindfoilOutput, target_ndc: vec2<f32>, guess: vec2<f32>) -> f32 {
    let matrix = mat4x4<f32>(input.matrix_0, input.matrix_1, input.matrix_2, input.matrix_3);
    let bounds = path_header.bounds;
    let size = max(bounds.zw - bounds.xy, vec2<f32>(1e-6));
    let max_step = max(size.x, size.y) * 0.5;
    let center = (bounds.xy + bounds.zw) * 0.5;
    var position = select(center, clamp(guess, bounds.xy - size, bounds.zw + size), all(guess == guess));
    for (var stage = 1u; stage <= input.warp_stages; stage += 1u) {
        let amount = input.amount * f32(stage) / f32(input.warp_stages);
        position = newton_step(position, target_ndc, matrix, input.motion, amount, max_step);
        position = newton_step(position, target_ndc, matrix, input.motion, amount, max_step);
    }
    position = newton_step(position, target_ndc, matrix, input.motion, input.amount, max_step);
    let sample = warp_sample(position, target_ndc, matrix, input.motion, input.amount);
    let jacobian_det = det_2x2(mat2x2<f32>(sample.jacobian_x, sample.jacobian_y));
    let dimensions = vec2<f32>(f32(u_buffer.u_width), f32(u_buffer.u_height));
    let residual = abs(sample.offset) * dimensions * 0.5;
    if !sample.visible || abs(jacobian_det) < 1e-20 || any(residual > vec2<f32>(WARP_TOLERANCE)) { return 0.0; }
    if u_buffer.u_antialiasing == 0u {
        return winding_sample(position);
    }
    // 1 ピクセル分の NDC 移動量を局所座標へ写し、fwidth と同じ形でフットプリントにする。
    let inverse = inverse_2x2(mat2x2<f32>(sample.jacobian_x, sample.jacobian_y), jacobian_det);
    let footprint = abs(inverse[0]) * (2.0 / dimensions.x) + abs(inverse[1]) * (2.0 / dimensions.y);
    return winding_integral(position, max(footprint, vec2<f32>(1e-9)));
}

const WARP_TOLERANCE: f32 = 0.25;

fn monotone_root(quadratic: f32, linear: f32, start: f32, end: f32, value: f32) -> f32 {
    let rising = end >= start;
    if select(start <= value, start >= value, rising) { return 0.0; }
    if select(end >= value, end <= value, rising) { return 1.0; }
    let constant = start - value;
    if abs(quadratic) < 1e-12 * max(abs(linear), 1.0) {
        return clamp(-constant / linear, 0.0, 1.0);
    }
    let radical = sqrt(max(linear * linear - 4.0 * quadratic * constant, 0.0));
    let stable = -0.5 * (linear + select(-radical, radical, linear >= 0.0));
    let first = (linear < 0.0) == rising;
    let numerator = select(constant, stable, first);
    let denominator = select(stable, quadratic, first);
    return clamp(numerator / select(1.0, denominator, denominator != 0.0), 0.0, 1.0);
}

fn inside_integral(quadratic: vec2<f32>, linear: vec2<f32>, start_x: f32, first: f32, last: f32, half_width: f32) -> f32 {
    let middle = (first + last) * 0.5;
    let radius = max(last - first, 0.0) * 0.5;
    let horizontal = (quadratic.x * middle + linear.x) * middle + start_x + half_width;
    let derivative = 2.0 * quadratic * middle + linear;
    return 2.0 * radius * horizontal * derivative.y
        + (2.0 / 3.0) * radius * radius * radius * (quadratic.x * derivative.y + 2.0 * quadratic.y * derivative.x);
}

fn piece_integral(start: vec2<f32>, control: vec2<f32>, end: vec2<f32>, low: f32, high: f32, half_width: f32) -> f32 {
    let quadratic = start - 2.0 * control + end;
    let linear = 2.0 * (control - start);
    let rising_y = end.y >= start.y;
    let first = monotone_root(quadratic.y, linear.y, start.y, end.y, select(high, low, rising_y));
    let last = monotone_root(quadratic.y, linear.y, start.y, end.y, select(low, high, rising_y));
    if last <= first { return 0.0; }
    let left = clamp(monotone_root(quadratic.x, linear.x, start.x, end.x, -half_width), first, last);
    let right = clamp(monotone_root(quadratic.x, linear.x, start.x, end.x, half_width), first, last);
    let rising_x = end.x >= start.x;
    let inside_first = select(right, left, rising_x);
    let inside_last = max(select(left, right, rising_x), inside_first);
    let full_first = select(first, inside_last, rising_x);
    let full_last = select(inside_first, last, rising_x);
    let full_middle = (full_first + full_last) * 0.5;
    return inside_integral(quadratic, linear, start.x, inside_first, inside_last, half_width)
        + max(full_last - full_first, 0.0) * (2.0 * quadratic.y * full_middle + linear.y) * (2.0 * half_width);
}

fn row_index(offset: f32) -> u32 {
    return u32(clamp(floor(offset * path_header.inverse_height), 0.0, f32(path_header.band_count - 1u)));
}

fn winding_integral(center: vec2<f32>, footprint: vec2<f32>) -> f32 {
    let half_size = footprint * 0.5;
    let origin_y = path_header.bounds.y - center.y;
    let first_row = row_index(-origin_y - half_size.y);
    let last_row = row_index(-origin_y + half_size.y);
    var area = 0.0;
    for (var row = first_row; row <= last_row; row += 1u) {
        var low = -half_size.y;
        var high = half_size.y;
        if path_header.band_count > 1u {
            low = max(low, origin_y + f32(row) * path_header.band_height);
            high = min(high, origin_y + f32(row + 1u) * path_header.band_height);
        }
        if high <= low { continue; }
        let entry = path_rows[row];
        for (var index = 0u; index < entry.y; index += 1u) {
            let base = (entry.x + index) * 3u;
            let start = path_points[base] - center;
            let end = path_points[base + 2u] - center;
            if max(start.x, end.x) <= -half_size.x { break; }
            if min(start.y, end.y) >= high || max(start.y, end.y) <= low { continue; }
            if min(start.x, end.x) >= half_size.x {
                area += footprint.x * (clamp(end.y, low, high) - clamp(start.y, low, high));
            } else {
                area += piece_integral(start, path_points[base + 1u] - center, end, low, high, half_size.x);
            }
        }
    }
    return area / (footprint.x * footprint.y);
}

fn winding_sample(center: vec2<f32>) -> f32 {
    let entry = path_rows[row_index(center.y - path_header.bounds.y)];
    var winding = 0.0;
    for (var index = 0u; index < entry.y; index += 1u) {
        let base = (entry.x + index) * 3u;
        let start = path_points[base] - center;
        let end = path_points[base + 2u] - center;
        if max(start.x, end.x) <= 0.0 { break; }
        if min(start.y, end.y) > 0.0 || max(start.y, end.y) <= 0.0 { continue; }
        let control = path_points[base + 1u] - center;
        let quadratic = start - 2.0 * control + end;
        let linear = 2.0 * (control - start);
        let parameter = monotone_root(quadratic.y, linear.y, start.y, end.y, 0.0);
        if (quadratic.x * parameter + linear.x) * parameter + start.x > 0.0 {
            winding += select(-1.0, 1.0, end.y > start.y);
        }
    }
    return winding;
}

fn homography_local(input: WindfoilOutput, normalized: vec2<f32>) -> vec3<f32> {
    let homogeneous = vec3<f32>(normalized, 1.0);
    return vec3<f32>(dot(input.inverse_0, homogeneous), dot(input.inverse_1, homogeneous), dot(input.inverse_2, homogeneous));
}

/// ピクセルの四隅を局所座標へ戻した外接矩形を、被覆率を積分する範囲にする。
/// 真横に近い視点では 1 ピクセル内でもホモグラフィの歪みが大きく、中心での線形近似では細いグリフを取りこぼす。
/// 四隅のどれかが地平線を越える場合は外接矩形が有限にならないため、中心での微分で近似する。
fn homography_footprint(input: WindfoilOutput, normalized: vec2<f32>, local: vec2<f32>, denominator: f32) -> vec4<f32> {
    let half_pixel = 1.0 / vec2<f32>(f32(u_buffer.u_width), f32(u_buffer.u_height));
    var lower = vec2<f32>(1e30);
    var upper = vec2<f32>(-1e30);
    var bounded = true;
    for (var corner = 0u; corner < 4u; corner += 1u) {
        let offset = vec2<f32>(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
        let projected = homography_local(input, normalized + offset * half_pixel);
        bounded = bounded && projected.z * denominator > 0.0;
        let point = projected.xy / select(1.0, projected.z, projected.z != 0.0);
        lower = min(lower, point);
        upper = max(upper, point);
    }
    if bounded {
        return vec4<f32>((lower + upper) * 0.5, max(upper - lower, vec2<f32>(1e-9)));
    }
    let local_dx = (vec2<f32>(input.inverse_0.x, input.inverse_1.x) - local * input.inverse_2.x) / denominator;
    let local_dy = (vec2<f32>(input.inverse_0.y, input.inverse_1.y) - local * input.inverse_2.y) / denominator;
    return vec4<f32>(local, max((abs(local_dx) + abs(local_dy)) * 2.0 * half_pixel, vec2<f32>(1e-9)));
}

fn windfoil_color(input: WindfoilOutput, even_odd: bool) -> vec4<f32> {
    let dimensions = vec2<f32>(f32(u_buffer.u_width), f32(u_buffer.u_height));
    let normalized = input.position.xy / dimensions * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    let local_homogeneous = homography_local(input, normalized);
    let denominator = select(1.0, local_homogeneous.z, local_homogeneous.z != 0.0);
    let local = local_homogeneous.xy / denominator;
    var winding = 0.0;
    if input.warp_stages != 0u {
        winding = warped_winding(input, normalized, local);
    } else if u_buffer.u_antialiasing == 0u {
        winding = winding_sample(local);
    } else {
        let footprint = homography_footprint(input, normalized, local, denominator);
        winding = winding_integral(footprint.xy, footprint.zw);
    }
    let magnitude = abs(winding);
    let parity = magnitude - 2.0 * floor(magnitude * 0.5);
    let coverage = select(min(magnitude, 1.0), 1.0 - abs(1.0 - parity), even_odd);
    let alpha = coverage * input.color.a;
    return vec4<f32>(input.color.rgb * alpha, alpha);
}

@fragment
fn fs_windfoil_non_zero(input: WindfoilOutput) -> @location(0) vec4<f32> {
    return windfoil_color(input, false);
}

@fragment
fn fs_windfoil_even_odd(input: WindfoilOutput) -> @location(0) vec4<f32> {
    return windfoil_color(input, true);
}
