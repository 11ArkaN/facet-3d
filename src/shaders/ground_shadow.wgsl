struct GroundUniforms {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    params: vec4<f32>, // x = radius, y = opacity, z = enabled, w = unused
};

@group(0) @binding(0) var<uniform> ground: GroundUniforms;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

struct GroundOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_xz: vec2<f32>,
    @location(1) shadow_pos: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> GroundOut {
    let r = ground.params.x;
    var pts = array<vec2<f32>, 6>(
        vec2<f32>(-r, -r),
        vec2<f32>( r, -r),
        vec2<f32>( r,  r),
        vec2<f32>(-r, -r),
        vec2<f32>( r,  r),
        vec2<f32>(-r,  r)
    );
    let p = pts[idx];
    let wp = vec4<f32>(p.x, -0.0006, p.y, 1.0);
    var out: GroundOut;
    out.clip_pos = ground.view_proj * wp;
    out.world_xz = p;
    out.shadow_pos = ground.light_view_proj * wp;
    return out;
}

@fragment
fn fs_main(in: GroundOut) -> @location(0) vec4<f32> {
    if (ground.params.z < 0.5) {
        discard;
    }
    let proj = in.shadow_pos.xyz / in.shadow_pos.w;
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, -proj.y * 0.5 + 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj.z < 0.0 || proj.z > 1.0) {
        discard;
    }
    let depth = proj.z - 0.0005;
    let texel = 1.0 / 2048.0;
    var lit = 0.0;
    for (var y = -2; y <= 2; y++) {
        for (var x = -2; x <= 2; x++) {
            lit += textureSampleCompare(shadow_map, shadow_sampler, uv + vec2<f32>(f32(x), f32(y)) * texel, depth);
        }
    }
    lit /= 25.0;
    let shadow_strength = 1.0 - lit;
    if (shadow_strength < 0.005) {
        discard;
    }
    let dist_norm = length(in.world_xz) / max(ground.params.x, 0.001);
    let radial_fade = 1.0 - smoothstep(0.55, 0.98, dist_norm);
    let alpha = shadow_strength * ground.params.y * radial_fade;
    return vec4<f32>(0.02, 0.025, 0.035, alpha);
}
