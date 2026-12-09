// Vertex shader

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) tex_coords: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) tex_coords: vec2<f32>,
}

@vertex
fn vs_main(
    model: VertexInput,
) -> VertexOutput {
    var out: VertexOutput;
    out.tex_coords = model.tex_coords;
    out.clip_position = vec4<f32>(model.position, 1.0);
    return out;
}

// Fragment shader

@group(0) @binding(0)
var t_diffuse: texture_2d<f32>;
@group(0)@binding(1)
var s_diffuse: sampler;

// 文字レイヤーに掛けるレンズ（虫眼鏡）効果。座標はウィンドウ左上原点の物理ピクセル
struct ScreenLens {
    center: vec2<f32>,
    viewport: vec2<f32>,
    radius: f32,
    // レンズ中心での拡大率
    magnification: f32,
    // 0.0 で効果なし
    strength: f32,
    _padding: f32,
}

@group(0) @binding(2)
var<uniform> lens: ScreenLens;

// レンズ内の位置 t (中心 0〜縁 1) に応じて、中心からのずれを縮める倍率を返す。
// t * lens_scale(t) は単調増加で、縁では値も傾きも 1 になるので境界に段差が出ない
fn lens_scale(t: f32, magnification: f32) -> f32 {
    let s = t * t * (3.0 - 2.0 * t);
    return mix(1.0 / magnification, 1.0, s);
}

// テクスチャはストレートアルファなので、透明な texel の色が滲まないよう
// 乗算済みアルファで双線形補間する
fn sample_premultiplied_bilinear(uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_diffuse));
    let p = uv * vec2<f32>(size) - 0.5;
    let base = floor(p);
    let f = p - base;
    let max_index = size - 1;
    let i0 = clamp(vec2<i32>(base), vec2<i32>(0), max_index);
    let i1 = clamp(vec2<i32>(base) + 1, vec2<i32>(0), max_index);
    let c00 = textureLoad(t_diffuse, vec2<i32>(i0.x, i0.y), 0);
    let c10 = textureLoad(t_diffuse, vec2<i32>(i1.x, i0.y), 0);
    let c01 = textureLoad(t_diffuse, vec2<i32>(i0.x, i1.y), 0);
    let c11 = textureLoad(t_diffuse, vec2<i32>(i1.x, i1.y), 0);
    let p00 = vec4<f32>(c00.rgb * c00.a, c00.a);
    let p10 = vec4<f32>(c10.rgb * c10.a, c10.a);
    let p01 = vec4<f32>(c01.rgb * c01.a, c01.a);
    let p11 = vec4<f32>(c11.rgb * c11.a, c11.a);
    let premultiplied = mix(mix(p00, p10, f.x), mix(p01, p11, f.x), f.y);
    return vec4<f32>(premultiplied.rgb / max(premultiplied.a, 1e-8), premultiplied.a);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // textureSample は一様な制御フローで呼ぶ必要があるため、分岐の前に取得する
    let color = textureSample(t_diffuse, s_diffuse, in.tex_coords);
    if lens.strength <= 0.0 || lens.radius <= 0.0 || lens.magnification <= 1.0 {
        return color;
    }
    let pixel = in.tex_coords * lens.viewport;
    let offset = pixel - lens.center;
    let t = length(offset) / lens.radius;
    if t >= 1.0 {
        return color;
    }
    let magnification = mix(1.0, lens.magnification, clamp(lens.strength, 0.0, 1.0));
    let source = lens.center + offset * lens_scale(t, magnification);
    return sample_premultiplied_bilinear(source / lens.viewport);
}

@fragment
fn fs_resolve_straight(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(t_diffuse, s_diffuse, in.tex_coords);
    return vec4<f32>(color.rgb / max(color.a, 1e-8), color.a);
}
