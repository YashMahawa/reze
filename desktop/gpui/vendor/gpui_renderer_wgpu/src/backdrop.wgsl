// Backdrop blur: the frame under a surface is copied, shrunk to a quarter,
// blurred in two passes and drawn back inside the surface's rounded corners.

struct Params {
    bounds: vec4<f32>,  // origin, size (device pixels)
    clip: vec4<f32>,    // origin, size
    radii: vec4<f32>,   // top left, top right, bottom right, bottom left
    region: vec4<f32>,  // the copied part of the frame: origin, size
    extra: vec4<f32>,   // viewport size, opacity, blur radius in small texels
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;

struct Varying {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_full(@builtin(vertex_index) index: u32) -> Varying {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Varying(vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0), uv);
}

fn tap(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(picture, linear_sampler, uv, 0.0);
}

@fragment
fn fs_down(input: Varying) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(picture));
    return 0.25 * (tap(input.uv + texel * vec2<f32>(-1.0, -1.0))
        + tap(input.uv + texel * vec2<f32>(1.0, -1.0))
        + tap(input.uv + texel * vec2<f32>(-1.0, 1.0))
        + tap(input.uv + texel * vec2<f32>(1.0, 1.0)));
}

fn gaussian(uv: vec2<f32>, axis: vec2<f32>) -> vec4<f32> {
    let radius = max(params.extra.w, 1.0);
    let spacing = max(radius / 8.0, 1.0);
    let sigma = radius * 0.5;
    let texel = axis / vec2<f32>(textureDimensions(picture));
    var sum = vec4<f32>(0.0);
    var total = 0.0;
    for (var i = -8; i <= 8; i += 1) {
        let offset = f32(i) * spacing;
        let weight = exp(-0.5 * (offset / sigma) * (offset / sigma));
        sum += tap(uv + texel * offset) * weight;
        total += weight;
    }
    return sum / total;
}

@fragment
fn fs_horizontal(input: Varying) -> @location(0) vec4<f32> {
    return gaussian(input.uv, vec2<f32>(1.0, 0.0));
}

@fragment
fn fs_vertical(input: Varying) -> @location(0) vec4<f32> {
    return gaussian(input.uv, vec2<f32>(0.0, 1.0));
}

@vertex
fn vs_composite(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let unit = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let low = max(params.bounds.xy, params.clip.xy);
    let high = max(min(params.bounds.xy + params.bounds.zw, params.clip.xy + params.clip.zw), low);
    let ndc = mix(low, high, unit) / params.extra.xy;
    return vec4<f32>(ndc * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_composite(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let half_size = params.bounds.zw * 0.5;
    let from_center = position.xy - params.bounds.xy - half_size;
    var radius: f32;
    if (from_center.x < 0.0) {
        radius = select(params.radii.w, params.radii.x, from_center.y < 0.0);
    } else {
        radius = select(params.radii.z, params.radii.y, from_center.y < 0.0);
    }
    radius = min(radius, min(half_size.x, half_size.y));
    let corner = abs(from_center) - half_size + vec2<f32>(radius);
    let edge = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
    let coverage = clamp(0.5 - edge, 0.0, 1.0) * params.extra.z;
    return tap((position.xy - params.region.xy) / params.region.zw) * coverage;
}
