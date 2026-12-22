// Backdrop blur: the frame under a surface is copied, shrunk to a quarter,
// blurred in two passes and drawn back inside the surface's rounded corners.
// The same as gpui_renderer_wgpu's `backdrop.wgsl`.

cbuffer BackdropParams: register(b2) {
    float4 bounds;  // origin, size (device pixels)
    float4 mask;    // origin, size
    float4 radii;   // top left, top right, bottom right, bottom left
    float4 region;  // the copied part of the frame: origin, size
    float4 extra;   // viewport size, opacity, blur radius in small texels
};

Texture2D<float4> picture: register(t0);
SamplerState linear_sampler: register(s0);

struct Varying {
    float4 position: SV_Position;
    float2 uv: TEXCOORD0;
};

Varying backdrop_full_vertex(uint index: SV_VertexID) {
    Varying output;
    output.uv = float2((index << 1) & 2, index & 2);
    output.position = float4(output.uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return output;
}

float4 tap(float2 uv) {
    return picture.SampleLevel(linear_sampler, uv, 0.0);
}

float2 texel_size() {
    float2 size;
    picture.GetDimensions(size.x, size.y);
    return 1.0 / size;
}

float4 backdrop_down_fragment(Varying input): SV_Target {
    float2 texel = texel_size();
    return 0.25 * (tap(input.uv + texel * float2(-1.0, -1.0))
        + tap(input.uv + texel * float2(1.0, -1.0))
        + tap(input.uv + texel * float2(-1.0, 1.0))
        + tap(input.uv + texel * float2(1.0, 1.0)));
}

float4 gaussian(float2 uv, float2 axis) {
    float radius = max(extra.w, 1.0);
    float spacing = max(radius / 8.0, 1.0);
    float sigma = radius * 0.5;
    float2 texel = axis * texel_size();
    float4 sum = 0.0;
    float total = 0.0;
    [unroll]
    for (int i = -8; i <= 8; i += 1) {
        float offset = float(i) * spacing;
        float weight = exp(-0.5 * (offset / sigma) * (offset / sigma));
        sum += tap(uv + texel * offset) * weight;
        total += weight;
    }
    return sum / total;
}

float4 backdrop_horizontal_fragment(Varying input): SV_Target {
    return gaussian(input.uv, float2(1.0, 0.0));
}

float4 backdrop_vertical_fragment(Varying input): SV_Target {
    return gaussian(input.uv, float2(0.0, 1.0));
}

float4 backdrop_composite_vertex(uint index: SV_VertexID): SV_Position {
    float2 unit = float2(index & 1, (index >> 1) & 1);
    float2 low = max(bounds.xy, mask.xy);
    float2 high = max(min(bounds.xy + bounds.zw, mask.xy + mask.zw), low);
    float2 ndc = lerp(low, high, unit) / extra.xy;
    return float4(ndc * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
}

float4 backdrop_composite_fragment(float4 position: SV_Position): SV_Target {
    float2 half_size = bounds.zw * 0.5;
    float2 from_center = position.xy - bounds.xy - half_size;
    float radius;
    if (from_center.x < 0.0) {
        radius = from_center.y < 0.0 ? radii.x : radii.w;
    } else {
        radius = from_center.y < 0.0 ? radii.y : radii.z;
    }
    radius = min(radius, min(half_size.x, half_size.y));
    float2 corner = abs(from_center) - half_size + radius;
    float edge = length(max(corner, 0.0)) + min(max(corner.x, corner.y), 0.0) - radius;
    float coverage = saturate(0.5 - edge) * extra.z;
    return tap((position.xy - region.xy) / region.zw) * coverage;
}
