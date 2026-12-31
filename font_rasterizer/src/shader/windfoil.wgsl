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
    // レンズ効果。座標はウィンドウ左上原点の物理ピクセルで、u_lens_viewport がその基準のウィンドウサイズ
    u_lens_center: vec2<f32>,
    u_lens_viewport: vec2<f32>,
    // 0 以下ならレンズなし
    u_lens_radius: f32,
    u_lens_magnification: f32,
    // 帯の法線（単位ベクトル）。ゼロなら円のレンズ
    u_lens_band_normal: vec2<f32>,
    // 帯の長さの半分
    u_lens_band_half_length: f32,
};

@group(0) @binding(0)
var<uniform> u_buffer: Uniforms;

// ---- レンズ効果 ----
// 画面上の点 p に、中心へ lens_scale 倍だけ寄せた点のアウトラインを映す。
// アウトラインをレンズ越しの位置で評価し直すので、拡大してもテクスチャのようにぼやけない。
// 円のレンズは中心からの距離、帯のレンズは角の丸い長方形 (超楕円) の等高線で拡大率が決まる。
// どちらの距離も中心からのずれに比例して伸びるので、中心に向かって一様に縮めても逆写像を 1 次元で解ける。

fn lens_enabled() -> bool {
    return u_buffer.u_lens_radius > 0.0 && u_buffer.u_lens_magnification > 1.0;
}

fn lens_is_band() -> bool {
    return any(u_buffer.u_lens_band_normal != vec2<f32>(0.0));
}

// レンズ内の位置 t (中心 0〜縁 1) で、中心からのずれを縮める倍率。
// t * lens_scale(t) は単調増加で、縁では値も傾きも 1 になるので境界に段差が出ない。
fn lens_scale(t: f32) -> f32 {
    let smooth_t = t * t * (3.0 - 2.0 * t);
    return mix(1.0 / u_buffer.u_lens_magnification, 1.0, smooth_t);
}

fn ndc_to_lens_pixel(ndc: vec2<f32>) -> vec2<f32> {
    return (ndc * vec2<f32>(0.5, -0.5) + 0.5) * u_buffer.u_lens_viewport;
}

fn lens_pixel_to_ndc(pixel: vec2<f32>) -> vec2<f32> {
    return (pixel / u_buffer.u_lens_viewport - 0.5) * vec2<f32>(2.0, -2.0);
}

/// レンズの中心からのずれ (ピクセル) を、拡大率を決める距離にする。縁で u_lens_radius になる。
fn lens_distance(offset: vec2<f32>) -> f32 {
    if lens_is_band() {
        let normal = u_buffer.u_lens_band_normal;
        let along = abs(dot(offset, vec2<f32>(normal.y, -normal.x)))
            * (u_buffer.u_lens_radius / u_buffer.u_lens_band_half_length);
        let across = abs(dot(offset, normal));
        // 4 乗の超楕円で、帯の中ほどは平らに、端は丸くする
        let scale = max(along, across);
        if scale <= 0.0 { return 0.0; }
        let a = along / scale;
        let b = across / scale;
        return scale * sqrt(sqrt(a * a * a * a + b * b * b * b));
    }
    return length(offset);
}

fn inside_lens(ndc: vec2<f32>) -> bool {
    return lens_enabled() && lens_distance(ndc_to_lens_pixel(ndc) - u_buffer.u_lens_center) < u_buffer.u_lens_radius;
}

/// 画面上の点 (NDC) に映る、レンズを通す前の点 (NDC)。
fn lens_source(ndc: vec2<f32>) -> vec2<f32> {
    if !inside_lens(ndc) { return ndc; }
    let offset = ndc_to_lens_pixel(ndc) - u_buffer.u_lens_center;
    let t = lens_distance(offset) / u_buffer.u_lens_radius;
    return lens_pixel_to_ndc(u_buffer.u_lens_center + offset * lens_scale(t));
}

/// lens_source の逆写像。レンズを通す前の点 (NDC) が画面上で映る位置を返す。
/// 距離 r に対して u * lens_scale(u / R) = r を満たす u を二分法で求め、ずれを u / r 倍する。
fn lens_destination(ndc: vec2<f32>) -> vec2<f32> {
    if !inside_lens(ndc) { return ndc; }
    let offset = ndc_to_lens_pixel(ndc) - u_buffer.u_lens_center;
    let distance_source = lens_distance(offset);
    if distance_source <= 0.0 { return ndc; }
    let radius = u_buffer.u_lens_radius;
    // lens_scale は 1/m〜1 なので解は r〜min(r*m, R) にある
    var low = distance_source;
    var high = min(distance_source * u_buffer.u_lens_magnification, radius);
    for (var step = 0u; step < 16u; step += 1u) {
        let middle = (low + high) * 0.5;
        if middle * lens_scale(middle / radius) < distance_source {
            low = middle;
        } else {
            high = middle;
        }
    }
    let distance_destination = (low + high) * 0.5;
    return lens_pixel_to_ndc(u_buffer.u_lens_center + offset * (distance_destination / distance_source));
}

/// 画面上の 1 ピクセルの x, y 方向の幅が、レンズを通す前の NDC でどう見えるか。
struct LensPixelSteps {
    x: vec2<f32>,
    y: vec2<f32>,
};

fn lens_pixel_steps(ndc: vec2<f32>, half_pixel: vec2<f32>) -> LensPixelSteps {
    let dx = vec2<f32>(half_pixel.x, 0.0);
    let dy = vec2<f32>(0.0, half_pixel.y);
    return LensPixelSteps(lens_source(ndc + dx) - lens_source(ndc - dx), lens_source(ndc + dy) - lens_source(ndc - dy));
}

/// NDC の矩形が画面上で覆いうる範囲。レンズ内の点は中心から最大で拡大率倍まで外へ動き、
/// レンズの外へは出ないので、拡大率倍した矩形とレンズの外接矩形の共通部分を足せば覆える。
fn lens_expanded_bounds(bounds: ProjectedBounds) -> ProjectedBounds {
    if !lens_enabled() { return bounds; }
    // NDC は y が上向きなので、ピクセル座標にすると上下が入れ替わる
    let pixel_a = ndc_to_lens_pixel(bounds.lower);
    let pixel_b = ndc_to_lens_pixel(bounds.upper);
    let pixel_lower = min(pixel_a, pixel_b);
    let pixel_upper = max(pixel_a, pixel_b);
    let center = u_buffer.u_lens_center;
    let radius = u_buffer.u_lens_radius;
    var lens_half_size = vec2<f32>(radius);
    if lens_is_band() {
        // 帯は向きに沿った長方形に収まる
        let normal = abs(u_buffer.u_lens_band_normal);
        lens_half_size = normal.yx * u_buffer.u_lens_band_half_length + normal * radius;
        let nearest = clamp(center, pixel_lower, pixel_upper);
        if any(abs(nearest - center) >= lens_half_size) { return bounds; }
    } else {
        let nearest = clamp(center, pixel_lower, pixel_upper);
        if distance(nearest, center) >= radius { return bounds; }
    }
    let magnification = u_buffer.u_lens_magnification;
    let scaled_lower = max(center + (pixel_lower - center) * magnification, center - lens_half_size);
    let scaled_upper = min(center + (pixel_upper - center) * magnification, center + lens_half_size);
    let ndc_a = lens_pixel_to_ndc(min(pixel_lower, scaled_lower));
    let ndc_b = lens_pixel_to_ndc(max(pixel_upper, scaled_upper));
    return ProjectedBounds(min(ndc_a, ndc_b), max(ndc_a, ndc_b));
}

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
    // モーフィングの (イージング, 開始時刻, 期間)。イージングは motion と同じビット配置。
    @location(15) morph: vec3<u32>,
};

/// motion のビット配置で指定されたイージングで、開始時刻からの経過時間を 0〜1 の進行度にする。
fn easing_progress(motion: u32, start_time: u32, duration: u32) -> f32 {
    let ease_in = bit_check(motion, 30u);
    let ease_out = bit_check(motion, 29u);
    let is_loop = bit_check(motion, 28u);
    let to_current = bit_check(motion, 27u);
    let turn_back = bit_check(motion, 26u);
    let easing_type = bit_range(motion, 19u, 16u);

    var v = 0f;
    var easing_position = u_buffer.u_time - start_time;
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
        return easing_function(1f - v, easing_type, ease_out, ease_in);
    }
    return easing_function(v, easing_type, ease_in, ease_out);
}

/// 時間と gain から決まる変形量。距離依存の係数を掛ける前の値を返す。
fn motion_amount(instances: InstancesInput) -> f32 {
    return easing_progress(instances.motion, instances.start_time, instances.duration) * instances.gain;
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
    // 1 ならカラーグリフのレイヤーで、インスタンスの色の代わりに layer_color で塗る。
    has_layer_color: u32,
    layer_color: vec4<f32>,
    // モーフィング用のパス数
    morph_path_count: u32,
};

struct PathRange {
    curve_offset: u32,
    curve_count: u32,
};

@group(1) @binding(0) var<storage, read> path_points: array<vec2<f32>>;
@group(1) @binding(1) var<storage, read> path_rows: array<vec2<u32>>;
@group(1) @binding(2) var<uniform> path_header: WindfoilHeader;
@group(1) @binding(3) var<storage, read> path_curves: array<vec2<f32>>;
@group(1) @binding(4) var<storage, read> path_ranges: array<PathRange>;
// モーフィングの変形後のグリフ。モーフ用の entry point からだけ参照する。
@group(2) @binding(2) var<uniform> morph_header: WindfoilHeader;
@group(2) @binding(3) var<storage, read> morph_curves: array<vec2<f32>>;
@group(2) @binding(4) var<storage, read> morph_ranges: array<PathRange>;

struct WindfoilOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) @interpolate(flat) matrix_0: vec4<f32>,
    @location(2) @interpolate(flat) matrix_1: vec4<f32>,
    @location(3) @interpolate(flat) matrix_2: vec4<f32>,
    @location(4) @interpolate(flat) matrix_3: vec4<f32>,
    @location(5) @interpolate(flat) motion: u32,
    @location(6) @interpolate(flat) amount: f32,
    // 1 の場合は変形格子のメッシュとして描かれ、local から Newton 法で局所座標を補正する。
    // 0 の場合は inverse_* のホモグラフィだけで局所座標へ戻せる。
    @location(7) @interpolate(flat) warped: u32,
    @location(8) @interpolate(flat) inverse_0: vec3<f32>,
    @location(9) @interpolate(flat) inverse_1: vec3<f32>,
    @location(10) @interpolate(flat) inverse_2: vec3<f32>,
    // 変形格子の頂点が持つ変形前の局所座標。三角形内では透視補正つきで補間され、逆写像の初期値になる。
    @location(11) local: vec2<f32>,
    // グリフの外接矩形。モーフィングでは変形前後の和集合。
    @location(12) @interpolate(flat) bounds: vec4<f32>,
    // モーフィングのイージング済み進行度。0 で変形前、1 で変形後のグリフ。
    @location(13) @interpolate(flat) morph_t: f32,
    // モーフィングのイージングのビット (曲線の対応付けの規則を含む)
    @location(14) @interpolate(flat) morph_flags: u32,
};

/// 1 頂点シェーダー呼び出しで描く四角形の頂点数。これ以降の頂点番号は変形格子のメッシュに使う。
const QUAD_VERTICES: u32 = 6u;
/// 変形格子の分割数。Rust 側の WARP_MESH_VERTICES と合わせる。
const WARP_GRID: u32 = 12u;
/// 変形格子の外周を広げる画素数。アンチエイリアスで縁の外側にも色が付く分を覆う。
const WARP_EDGE_PIXELS: f32 = 2.0;
/// 補間した局所座標から始める Newton 法の反復回数。
const WARP_NEWTON_STEPS: u32 = 2u;

/// TriangleList の 2 三角形で四角形を作るときの、頂点番号 (0..6) に対応する角。
fn quad_corner(vertex: u32) -> vec2<f32> {
    return vec2<f32>(f32((0x32u >> vertex) & 1u), f32((0x2Cu >> vertex) & 1u));
}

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

/// 変形格子の外周の頂点を、画面上で WARP_EDGE_PIXELS 画素ぶん外へ広げる局所座標の量。
/// 外向きに動かしたときの画面上の縁からの距離は |det J| / |J t| (t は縁の接線方向) なので、その逆数を掛ける。
fn warp_edge_margin(position: vec2<f32>, matrix: mat4x4<f32>, motion: u32, amount: f32, limit: f32) -> vec2<f32> {
    let sample = warp_sample(position, vec2<f32>(0.0), matrix, motion, amount);
    let half_size = vec2<f32>(f32(u_buffer.u_width), f32(u_buffer.u_height)) * 0.5;
    let jacobian_x = sample.jacobian_x * half_size;
    let jacobian_y = sample.jacobian_y * half_size;
    let determinant = abs(det_2x2(mat2x2<f32>(jacobian_x, jacobian_y)));
    if !sample.visible || determinant < 1e-20 { return vec2<f32>(limit); }
    let margin = WARP_EDGE_PIXELS * vec2<f32>(length(jacobian_y), length(jacobian_x)) / determinant;
    return min(margin, vec2<f32>(limit));
}

/// 変形格子のメッシュの頂点 (セルごとに 2 三角形) に対応する変形前の局所座標。
fn warp_mesh_local(index: u32, matrix: mat4x4<f32>, motion: u32, amount: f32, bounds: vec4<f32>) -> vec2<f32> {
    let cell = index / QUAD_VERTICES;
    let grid = vec2<u32>(cell % WARP_GRID, cell / WARP_GRID) + vec2<u32>(quad_corner(index % QUAD_VERTICES));
    let size = max(bounds.zw - bounds.xy, vec2<f32>(1e-6));
    let position = mix(bounds.xy, bounds.zw, vec2<f32>(grid) / f32(WARP_GRID));
    let outward = vec2<f32>(select(0.0, -1.0, grid.x == 0u) + select(0.0, 1.0, grid.x == WARP_GRID),
        select(0.0, -1.0, grid.y == 0u) + select(0.0, 1.0, grid.y == WARP_GRID));
    if all(outward == vec2<f32>(0.0)) { return position; }
    // 隣り合うセルの三角形も同じ格子点から同じ値を計算するので、メッシュに隙間はできない。
    let margin = warp_edge_margin(position, matrix, motion, amount, max(size.x, size.y) / f32(WARP_GRID));
    return position + outward * margin;
}

@vertex
fn vs_windfoil(@builtin(vertex_index) vertex: u32, instances: InstancesInput, @location(14) opacity: f32) -> WindfoilOutput {
    return windfoil_vertex(vertex, instances, opacity, path_header.bounds);
}

/// 変形前 (group 1) と変形後 (group 2) の両方を覆う外接矩形。空のグリフは原点を含めないように除く。
fn morph_bounds() -> vec4<f32> {
    let before = path_header.bounds;
    let after = morph_header.bounds;
    if path_header.morph_path_count == 0u { return after; }
    if morph_header.morph_path_count == 0u { return before; }
    return vec4<f32>(min(before.xy, after.xy), max(before.zw, after.zw));
}

@vertex
fn vs_windfoil_morph(@builtin(vertex_index) vertex: u32, instances: InstancesInput, @location(14) opacity: f32) -> WindfoilOutput {
    var output = windfoil_vertex(vertex, instances, opacity, morph_bounds());
    output.morph_t = easing_progress(instances.morph.x, instances.morph.y, instances.morph.z);
    output.morph_flags = instances.morph.x;
    return output;
}

fn windfoil_vertex(vertex: u32, instances: InstancesInput, opacity: f32, bounds: vec4<f32>) -> WindfoilOutput {
    var output: WindfoilOutput;
    output.bounds = bounds;
    output.morph_t = 1.0;
    output.morph_flags = 0u;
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
    output.warped = 0u;
    output.position = vec4<f32>(2.0, 2.0, 0.0, 1.0);
    let warped = needs_warp(motion, amount);

    // 非線形変形は変形格子のメッシュで描き、四角形の頂点は画面外へ潰す。
    if vertex >= QUAD_VERTICES {
        if !warped { return output; }
        let local = warp_mesh_local(vertex - QUAD_VERTICES, matrix, motion, amount, bounds);
        output.warped = 1u;
        output.local = local;
        let clip = deformed_clip(local, matrix, motion, amount);
        // 格子の頂点をレンズで拡大された位置へ動かす。局所座標は透視補正つきで補間されるので w は変えない
        if clip.w > 0.0 {
            output.position = vec4<f32>(lens_destination(clip.xy / clip.w) * clip.w, clip.zw);
        } else {
            output.position = clip;
        }
        return output;
    }
    if warped { return output; }

    let corner = quad_corner(vertex);
    let padding = 2.0 / vec2<f32>(f32(u_buffer.u_width), f32(u_buffer.u_height));
    let origin = deformed_clip(vec2<f32>(0.0), matrix, motion, amount);
    let horizontal = deformed_clip(vec2<f32>(1.0, 0.0), matrix, motion, amount) - origin;
    let vertical = deformed_clip(vec2<f32>(0.0, 1.0), matrix, motion, amount) - origin;
    output.inverse_0 = cross(vertical.xyw, origin.xyw);
    output.inverse_1 = cross(origin.xyw, horizontal.xyw);
    output.inverse_2 = cross(horizontal.xyw, vertical.xyw);

    let determinant = dot(horizontal.xyw, output.inverse_0);
    if abs(determinant) <= 1e-12 { return output; }

    let corners = array<vec2<f32>, 4>(bounds.xy, vec2<f32>(bounds.z, bounds.y), bounds.zw, vec2<f32>(bounds.x, bounds.w));
    var projected = ProjectedBounds(vec2<f32>(1e30), vec2<f32>(-1e30));
    for (var index = 0u; index < 4u; index += 1u) {
        let first = origin + horizontal * corners[index].x + vertical * corners[index].y;
        let last = origin + horizontal * corners[(index + 1u) % 4u].x + vertical * corners[(index + 1u) % 4u].y;
        projected = clipped_edge_bounds(first, last, projected);
    }
    if any(projected.upper < projected.lower) { return output; }
    let expanded = lens_expanded_bounds(ProjectedBounds(projected.lower - padding, projected.upper + padding));
    let lower = max(expanded.lower, vec2<f32>(-1.0) - padding);
    let upper = min(expanded.upper, vec2<f32>(1.0) + padding);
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

/// ピクセルに対応するグリフの局所座標と、被覆率を積分する範囲。
struct LocalSample {
    // false なら対応する局所座標がなく、塗らない
    valid: bool,
    center: vec2<f32>,
    // アンチエイリアスなしの場合は使わない
    footprint: vec2<f32>,
};

/// ピクセルを変形前の局所座標へ戻す。
/// メッシュで補間した局所座標は折れ線近似の誤差しか含まないので、少ない Newton 法の反復で収束する。
/// 逆写像が求まらないピクセルは対応が曖昧なため塗らない。
/// pixel_ndc はピクセル中心の NDC、target_ndc はそれをレンズ越しに見た位置。
fn warped_local(input: WindfoilOutput, pixel_ndc: vec2<f32>, target_ndc: vec2<f32>) -> LocalSample {
    let matrix = mat4x4<f32>(input.matrix_0, input.matrix_1, input.matrix_2, input.matrix_3);
    let bounds = input.bounds;
    let size = max(bounds.zw - bounds.xy, vec2<f32>(1e-6));
    // 1 回の移動をセル 1 つ分に抑え、折り返しで重なった別の層の解へ飛ばないようにする。
    let max_step = max(size.x, size.y) / f32(WARP_GRID);
    var position = input.local;
    for (var step = 0u; step < WARP_NEWTON_STEPS; step += 1u) {
        position = newton_step(position, target_ndc, matrix, input.motion, input.amount, max_step);
    }
    let sample = warp_sample(position, target_ndc, matrix, input.motion, input.amount);
    let jacobian_det = det_2x2(mat2x2<f32>(sample.jacobian_x, sample.jacobian_y));
    let dimensions = vec2<f32>(f32(u_buffer.u_width), f32(u_buffer.u_height));
    let residual = abs(sample.offset) * dimensions * 0.5;
    if !sample.visible || abs(jacobian_det) < 1e-20 || any(residual > vec2<f32>(WARP_TOLERANCE)) {
        return LocalSample(false, position, vec2<f32>(0.0));
    }
    if u_buffer.u_antialiasing == 0u {
        return LocalSample(true, position, vec2<f32>(0.0));
    }
    // 1 ピクセル分の NDC 移動量を局所座標へ写し、fwidth と同じ形でフットプリントにする。
    let inverse = inverse_2x2(mat2x2<f32>(sample.jacobian_x, sample.jacobian_y), jacobian_det);
    var footprint = abs(inverse[0]) * (2.0 / dimensions.x) + abs(inverse[1]) * (2.0 / dimensions.y);
    if inside_lens(pixel_ndc) {
        let steps = lens_pixel_steps(pixel_ndc, 1.0 / dimensions);
        footprint = abs(inverse * steps.x) + abs(inverse * steps.y);
    }
    return LocalSample(true, position, max(footprint, vec2<f32>(1e-9)));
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
    let lensed = inside_lens(normalized);
    var lower = vec2<f32>(1e30);
    var upper = vec2<f32>(-1e30);
    var bounded = true;
    for (var corner = 0u; corner < 4u; corner += 1u) {
        let offset = vec2<f32>(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
        var corner_ndc = normalized + offset * half_pixel;
        if lensed {
            corner_ndc = lens_source(corner_ndc);
        }
        let projected = homography_local(input, corner_ndc);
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
    if lensed {
        let steps = lens_pixel_steps(normalized, half_pixel);
        let footprint = abs(local_dx * steps.x.x + local_dy * steps.x.y) + abs(local_dx * steps.y.x + local_dy * steps.y.y);
        return vec4<f32>(local, max(footprint, vec2<f32>(1e-9)));
    }
    return vec4<f32>(local, max((abs(local_dx) + abs(local_dy)) * 2.0 * half_pixel, vec2<f32>(1e-9)));
}

/// ピクセル中心に対応する局所座標を、変形格子 (Newton 法) またはホモグラフィで求める。
fn local_sample(input: WindfoilOutput) -> LocalSample {
    let dimensions = vec2<f32>(f32(u_buffer.u_width), f32(u_buffer.u_height));
    let pixel_ndc = input.position.xy / dimensions * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    let normalized = lens_source(pixel_ndc);
    if input.warped != 0u {
        return warped_local(input, pixel_ndc, normalized);
    }
    let local_homogeneous = homography_local(input, normalized);
    let denominator = select(1.0, local_homogeneous.z, local_homogeneous.z != 0.0);
    let local = local_homogeneous.xy / denominator;
    if u_buffer.u_antialiasing == 0u {
        return LocalSample(true, local, vec2<f32>(0.0));
    }
    let footprint = homography_footprint(input, pixel_ndc, local, denominator);
    return LocalSample(true, footprint.xy, footprint.zw);
}

fn windfoil_color(input: WindfoilOutput, winding: f32, even_odd: bool) -> vec4<f32> {
    let magnitude = abs(winding);
    let parity = magnitude - 2.0 * floor(magnitude * 0.5);
    let coverage = select(min(magnitude, 1.0), 1.0 - abs(1.0 - parity), even_odd);
    var color = input.color;
    if path_header.has_layer_color != 0u {
        // カラーグリフのレイヤー色。インスタンスの不透明度（フェードなど）は掛け合わせる。
        color = vec4<f32>(path_header.layer_color.rgb, path_header.layer_color.a * input.color.a);
    }
    let alpha = coverage * color.a;
    return vec4<f32>(color.rgb * alpha, alpha);
}

fn morph_windfoil_color(input: WindfoilOutput, winding: f32, even_odd: bool) -> vec4<f32> {
    let magnitude = abs(winding);
    let parity = magnitude - 2.0 * floor(magnitude * 0.5);
    let coverage = select(min(magnitude, 1.0), 1.0 - abs(1.0 - parity), even_odd);
    var before_color = input.color;
    if path_header.has_layer_color != 0u {
        before_color = vec4<f32>(path_header.layer_color.rgb, path_header.layer_color.a * input.color.a);
    }
    var after_color = input.color;
    if morph_header.has_layer_color != 0u {
        after_color = vec4<f32>(morph_header.layer_color.rgb, morph_header.layer_color.a * input.color.a);
    }
    // 片側にしか存在しないレイヤーは、実在する側と同じ色で空の輪郭から出入りする。
    if path_header.morph_path_count == 0u { before_color = after_color; }
    if morph_header.morph_path_count == 0u { after_color = before_color; }
    var color = mix(before_color, after_color, input.morph_t);
    if input.morph_t == 0.0 { color = before_color; }
    if input.morph_t == 1.0 { color = after_color; }
    let alpha = coverage * color.a;
    return vec4<f32>(color.rgb * alpha, alpha);
}

fn glyph_winding(input: WindfoilOutput) -> f32 {
    let sample = local_sample(input);
    if !sample.valid { return 0.0; }
    if u_buffer.u_antialiasing == 0u {
        return winding_sample(sample.center);
    }
    return winding_integral(sample.center, sample.footprint);
}

@fragment
fn fs_windfoil_non_zero(input: WindfoilOutput) -> @location(0) vec4<f32> {
    return windfoil_color(input, glyph_winding(input), false);
}

@fragment
fn fs_windfoil_even_odd(input: WindfoilOutput) -> @location(0) vec4<f32> {
    return windfoil_color(input, glyph_winding(input), true);
}

// ---- モーフィング ----
// 変形前 (group 1) と変形後 (group 2) のパスを登場順で対応付け、各パス内の曲線を進行度で補間する。
// 対応するパスがない場合は、存在する側のパスの開始点へ退化する。
// 補間すると単調性もバンドの並びも保てないため、バンドは使わずに全曲線を見て、その場で単調な片に分ける。

/// MorphPairing::TailPadding を表すビット (MotionFlags の予約ビット 22)。
const MORPH_TAIL_PADDING_BIT: u32 = 22u;

struct Curve {
    start: vec2<f32>,
    control: vec2<f32>,
    end: vec2<f32>,
};

fn point_curve(point: vec2<f32>) -> Curve {
    return Curve(point, point, point);
}

fn from_curve(index: u32) -> Curve {
    return Curve(path_curves[index * 3u], path_curves[index * 3u + 1u], path_curves[index * 3u + 2u]);
}

fn to_curve(index: u32) -> Curve {
    return Curve(morph_curves[index * 3u], morph_curves[index * 3u + 1u], morph_curves[index * 3u + 2u]);
}

/// 曲線数 count のパスで index j に対応させる曲線の番号と、終点に潰すかどうか (y が 1)。
/// longest は対応する 2 パスのうち多い方の曲線数。少ない側の不足分は対応元の曲線の終点に潰す。
fn morph_pair_index(count: u32, longest: u32, j: u32, tail_padding: bool) -> vec2<u32> {
    if count == longest { return vec2<u32>(j, 0u); }
    if tail_padding {
        if j < count { return vec2<u32>(j, 0u); }
        return vec2<u32>(count - 1u, 1u);
    }
    let k = j * count / longest;
    let first = j == 0u || k != (j - 1u) * count / longest;
    return vec2<u32>(k, select(1u, 0u, first));
}

fn morph_pair_curve(
    from_path: PathRange,
    to_path: PathRange,
    j: u32,
    longest: u32,
    t: f32,
    tail_padding: bool,
) -> Curve {
    var before = point_curve(vec2<f32>(0.0));
    if from_path.curve_count != 0u {
        let pair = morph_pair_index(from_path.curve_count, longest, j, tail_padding);
        before = from_curve(from_path.curve_offset + pair.x);
        if pair.y != 0u { before = point_curve(before.end); }
    } else {
        before = point_curve(to_curve(to_path.curve_offset).start);
    }
    var after = point_curve(vec2<f32>(0.0));
    if to_path.curve_count != 0u {
        let pair = morph_pair_index(to_path.curve_count, longest, j, tail_padding);
        after = to_curve(to_path.curve_offset + pair.x);
        if pair.y != 0u { after = point_curve(after.end); }
    } else {
        after = point_curve(from_curve(from_path.curve_offset).start);
    }
    if t == 0.0 { return before; }
    if t == 1.0 { return after; }
    return Curve(mix(before.start, after.start, t), mix(before.control, after.control, t), mix(before.end, after.end, t));
}

/// 2 次ベジェ曲線のパラメータ区間 [first, last] を切り出す。
fn sub_curve(curve: Curve, first: f32, last: f32) -> Curve {
    let quadratic = curve.start - 2.0 * curve.control + curve.end;
    let linear = 2.0 * (curve.control - curve.start);
    let start = (quadratic * first + linear) * first + curve.start;
    let end = (quadratic * last + linear) * last + curve.start;
    // 区間の始点での接線方向に、区間の長さの半分だけ進めた点が制御点になる
    let derivative = 2.0 * quadratic * first + linear;
    return Curve(start, start + derivative * ((last - first) * 0.5), end);
}

fn monotone_split(start: f32, control: f32, end: f32) -> f32 {
    let denominator = start - 2.0 * control + end;
    if denominator == 0.0 { return 1.0; }
    let parameter = (start - control) / denominator;
    return select(1.0, parameter, parameter > 0.0 && parameter < 1.0);
}

/// 各軸で単調になるように曲線を分ける位置 (最大 2 つ)。使わない位置は 1 になる。
fn monotone_splits(curve: Curve) -> vec2<f32> {
    let x = monotone_split(curve.start.x, curve.control.x, curve.end.x);
    let y = monotone_split(curve.start.y, curve.control.y, curve.end.y);
    return vec2<f32>(min(x, y), max(x, y));
}

/// 単調な曲線 1 つ分の、フットプリント [-half_size, half_size] 内での巻き数の積分。
fn monotone_area(start: vec2<f32>, control: vec2<f32>, end: vec2<f32>, half_size: vec2<f32>) -> f32 {
    if max(start.x, end.x) <= -half_size.x { return 0.0; }
    if min(start.y, end.y) >= half_size.y || max(start.y, end.y) <= -half_size.y { return 0.0; }
    if min(start.x, end.x) >= half_size.x {
        return 2.0 * half_size.x * (clamp(end.y, -half_size.y, half_size.y) - clamp(start.y, -half_size.y, half_size.y));
    }
    return piece_integral(start, control, end, -half_size.y, half_size.y, half_size.x);
}

/// 単調な曲線 1 つ分の、中心から右へ伸ばした半直線との交差による巻き数。
fn monotone_crossing(start: vec2<f32>, control: vec2<f32>, end: vec2<f32>) -> f32 {
    if max(start.x, end.x) <= 0.0 { return 0.0; }
    if min(start.y, end.y) > 0.0 || max(start.y, end.y) <= 0.0 { return 0.0; }
    let quadratic = start - 2.0 * control + end;
    let linear = 2.0 * (control - start);
    let parameter = monotone_root(quadratic.y, linear.y, start.y, end.y, 0.0);
    if (quadratic.x * parameter + linear.x) * parameter + start.x > 0.0 {
        return select(-1.0, 1.0, end.y > start.y);
    }
    return 0.0;
}

fn monotone_winding(
    start: vec2<f32>,
    control: vec2<f32>,
    end: vec2<f32>,
    half_size: vec2<f32>,
    antialiasing: bool,
) -> f32 {
    if antialiasing {
        return monotone_area(start, control, end, half_size);
    }
    return monotone_crossing(start, control, end);
}

fn morph_curve_winding(curve: Curve, center: vec2<f32>, footprint: vec2<f32>, antialiasing: bool) -> f32 {
    let half_size = footprint * 0.5;
    let start = curve.start - center;
    let control = curve.control - center;
    let end = curve.end - center;
    // 制御点の凸包がフットプリントより左、または上下に外れていれば寄与しない
    let lowest = min(min(start, control), end);
    let highest = max(max(start, control), end);
    if highest.x <= -half_size.x || lowest.y >= half_size.y || highest.y <= -half_size.y { return 0.0; }
    let splits = monotone_splits(Curve(start, control, end));
    var winding = 0.0;
    if splits.x > 0.0 {
        let part = sub_curve(Curve(start, control, end), 0.0, splits.x);
        winding += monotone_winding(part.start, part.control, part.end, half_size, antialiasing);
    }
    if splits.y > splits.x {
        let part = sub_curve(Curve(start, control, end), splits.x, splits.y);
        winding += monotone_winding(part.start, part.control, part.end, half_size, antialiasing);
    }
    if splits.y < 1.0 {
        let part = sub_curve(Curve(start, control, end), splits.y, 1.0);
        winding += monotone_winding(part.start, part.control, part.end, half_size, antialiasing);
    }
    return winding;
}

/// AA ありなら footprint 内の巻き数の平均、なしならピクセル中心での巻き数を返す。
fn morph_winding(input: WindfoilOutput, center: vec2<f32>, footprint: vec2<f32>, antialiasing: bool) -> f32 {
    let path_count = max(path_header.morph_path_count, morph_header.morph_path_count);
    let tail_padding = bit_check(input.morph_flags, MORPH_TAIL_PADDING_BIT);
    var winding = 0.0;
    for (var path_index = 0u; path_index < path_count; path_index += 1u) {
        var from_path = PathRange(0u, 0u);
        if path_index < path_header.morph_path_count {
            from_path = path_ranges[path_index];
        }
        var to_path = PathRange(0u, 0u);
        if path_index < morph_header.morph_path_count {
            to_path = morph_ranges[path_index];
        }
        let longest = max(from_path.curve_count, to_path.curve_count);
        for (var j = 0u; j < longest; j += 1u) {
            let curve = morph_pair_curve(from_path, to_path, j, longest, input.morph_t, tail_padding);
            winding += morph_curve_winding(curve, center, footprint, antialiasing);
        }
    }
    if antialiasing {
        return winding / (footprint.x * footprint.y);
    }
    return winding;
}

fn morph_glyph_winding(input: WindfoilOutput) -> f32 {
    // 片側だけにあるレイヤーを空の輪郭へ完全に縮退させた終点では、
    // 浮動小数点誤差によるわずかな winding を残さない。
    if input.morph_t == 0.0 && path_header.morph_path_count == 0u { return 0.0; }
    if input.morph_t == 1.0 && morph_header.morph_path_count == 0u { return 0.0; }
    let sample = local_sample(input);
    if !sample.valid { return 0.0; }
    if u_buffer.u_antialiasing == 0u {
        return morph_winding(input, sample.center, vec2<f32>(0.0), false);
    }
    return morph_winding(input, sample.center, sample.footprint, true);
}

@fragment
fn fs_windfoil_morph_non_zero(input: WindfoilOutput) -> @location(0) vec4<f32> {
    return morph_windfoil_color(input, morph_glyph_winding(input), false);
}

@fragment
fn fs_windfoil_morph_even_odd(input: WindfoilOutput) -> @location(0) vec4<f32> {
    return morph_windfoil_color(input, morph_glyph_winding(input), true);
}
