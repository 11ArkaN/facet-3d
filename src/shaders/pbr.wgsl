// Facet Native PBR Shader (glTF 2.0 + KHR_materials_clearcoat + KHR_materials_transmission
// + KHR_materials_ior + KHR_materials_emissive_strength + KHR_materials_unlit + PCF Shadows)

struct SceneUniforms {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,      // xyz = eye, w = exposure
    key_light_dir: vec4<f32>,   // xyz = dir toward light, w = key intensity
    key_light_color: vec4<f32>, // rgb = color, w = env_intensity
    fill_light_dir: vec4<f32>,  // xyz = dir, w = fill intensity
    rim_light_dir: vec4<f32>,   // xyz = dir, w = rim intensity
    params: vec4<f32>,          // x = env_rot_rad, y = env_preset, z = shading_mode, w = tone_mapping
    flags: vec4<f32>,           // x = shadows_enabled, y = bg_r, z = bg_g, w = bg_b
};

struct MaterialUniforms {
    base_color_factor: vec4<f32>,
    emissive_factor_strength: vec4<f32>, // xyz = emissive_factor * strength, w = normal_scale
    pbr_params: vec4<f32>,               // x = metallic, y = roughness, z = occlusion_strength, w = alpha_cutoff
    ext_params: vec4<f32>,               // x = clearcoat, y = clearcoat_roughness, z = transmission, w = ior
    flags: vec4<u32>,                    // x = bitmask, y = alpha_mode (0=opaque,1=mask,2=blend), z = uv_sets_packed, w = unused
    base_uv_xform: vec4<f32>,            // xy = offset, zw = scale
    base_uv_rot: vec4<f32>,              // x = cos, y = sin, z = norm_cos, w = norm_sin
    norm_uv_xform: vec4<f32>,            // xy = offset, zw = scale
    mr_uv_xform: vec4<f32>,              // xy = offset, zw = scale
    mr_uv_rot: vec4<f32>,                // x = cos, y = sin, z = em_cos, w = em_sin
    em_uv_xform: vec4<f32>,              // xy = offset, zw = scale
};

// Material flag bits:
const FLAG_BASE_TEX: u32        = 1u << 0u;
const FLAG_MR_TEX: u32          = 1u << 1u;
const FLAG_NORM_TEX: u32        = 1u << 2u;
const FLAG_OCC_TEX: u32         = 1u << 3u;
const FLAG_EMISSIVE_TEX: u32    = 1u << 4u;
const FLAG_CC_TEX: u32          = 1u << 5u;
const FLAG_CC_ROUGH_TEX: u32    = 1u << 6u;
const FLAG_TRANS_TEX: u32       = 1u << 7u;
const FLAG_UNLIT: u32           = 1u << 8u;

@group(0) @binding(0) var<uniform> scene: SceneUniforms;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

@group(1) @binding(0) var<uniform> mat: MaterialUniforms;
@group(1) @binding(1) var base_color_tex: texture_2d<f32>;
@group(1) @binding(2) var base_color_samp: sampler;
@group(1) @binding(3) var mr_tex: texture_2d<f32>;
@group(1) @binding(4) var mr_samp: sampler;
@group(1) @binding(5) var normal_tex: texture_2d<f32>;
@group(1) @binding(6) var normal_samp: sampler;
@group(1) @binding(7) var occ_tex: texture_2d<f32>;
@group(1) @binding(8) var occ_samp: sampler;
@group(1) @binding(9) var emissive_tex: texture_2d<f32>;
@group(1) @binding(10) var emissive_samp: sampler;
@group(1) @binding(11) var clearcoat_tex: texture_2d<f32>;
@group(1) @binding(12) var clearcoat_samp: sampler;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv0: vec2<f32>,
    @location(4) uv1: vec2<f32>,
    @location(5) color: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) world_tangent: vec4<f32>,
    @location(3) uv0: vec2<f32>,
    @location(4) uv1: vec2<f32>,
    @location(5) color: vec4<f32>,
    @location(6) shadow_pos: vec4<f32>,
};

const PI: f32 = 3.14159265359;

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    let wp = vec4<f32>(v.position, 1.0);
    out.clip_pos = scene.view_proj * wp;
    out.world_pos = v.position;
    out.world_normal = v.normal;
    out.world_tangent = v.tangent;
    out.uv0 = v.uv0;
    out.uv1 = v.uv1;
    out.color = v.color;
    out.shadow_pos = scene.light_view_proj * wp;
    return out;
}

fn transform_uv(uv: vec2<f32>, xform: vec4<f32>, c: f32, s: f32) -> vec2<f32> {
    let scaled = uv * xform.zw;
    let rot = vec2<f32>(
        scaled.x * c + scaled.y * s,
        -scaled.x * s + scaled.y * c
    );
    return rot + xform.xy;
}

fn pick_uv(uv0: vec2<f32>, uv1: vec2<f32>, bit: u32) -> vec2<f32> {
    if ((mat.flags.z & (1u << bit)) != 0u) {
        return uv1;
    }
    return uv0;
}

fn rotate_y(v: vec3<f32>, angle: f32) -> vec3<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec3<f32>(v.x * c - v.z * s, v.y, v.x * s + v.z * c);
}

// Analytical HDR multi-softbox studio environment for physically plausible IBL
fn sample_environment(dir_in: vec3<f32>, roughness: f32) -> vec3<f32> {
    let d = normalize(rotate_y(dir_in, scene.params.x));
    let preset = u32(scene.params.y + 0.5);
    let r = clamp(roughness, 0.02, 1.0);
    // Specular lobe exponent controls softbox sharpness
    let sharp = mix(28.0, 1.8, r * r);
    let soft = mix(10.0, 1.4, r);

    var env = vec3<f32>(0.0);

    if (preset == 0u) {
        // Studio Softbox
        let hemi = mix(vec3<f32>(0.11, 0.12, 0.14), vec3<f32>(0.36, 0.39, 0.44), d.y * 0.5 + 0.5);
        let top_box = pow(max(dot(d, normalize(vec3<f32>(0.0, 1.0, 0.1))), 0.0), sharp) * vec3<f32>(2.4, 2.34, 2.24);
        let key_box = pow(max(dot(d, normalize(vec3<f32>(-0.72, 0.42, 0.55))), 0.0), sharp) * vec3<f32>(2.9, 2.65, 2.30);
        let fill_box = pow(max(dot(d, normalize(vec3<f32>(0.78, 0.28, 0.48))), 0.0), soft) * vec3<f32>(1.15, 1.32, 1.55);
        let rim_box = pow(max(dot(d, normalize(vec3<f32>(0.12, 0.48, -0.87))), 0.0), sharp) * vec3<f32>(1.85, 1.72, 1.55);
        env = hemi + top_box + key_box + fill_box + rim_box;
    } else if (preset == 1u) {
        // Daylight Courtyard
        let sky = mix(vec3<f32>(0.62, 0.72, 0.84), vec3<f32>(0.34, 0.56, 0.92), clamp(d.y, 0.0, 1.0));
        let ground = mix(vec3<f32>(0.32, 0.29, 0.26), vec3<f32>(0.50, 0.47, 0.42), clamp(d.y + 1.0, 0.0, 1.0));
        let base_col = mix(ground, sky, smoothstep(-0.08, 0.12, d.y));
        let sun = pow(max(dot(d, normalize(vec3<f32>(0.55, 0.68, 0.48))), 0.0), sharp * 2.4) * vec3<f32>(6.5, 5.9, 4.9);
        let bounce = pow(max(dot(d, normalize(vec3<f32>(-0.6, 0.18, -0.5))), 0.0), soft) * vec3<f32>(0.75, 0.82, 0.92);
        env = base_col + sun + bounce;
    } else if (preset == 2u) {
        // Industrial Warehouse
        let hemi = mix(vec3<f32>(0.14, 0.135, 0.13), vec3<f32>(0.26, 0.30, 0.36), d.y * 0.5 + 0.5);
        let bay1 = pow(max(dot(d, normalize(vec3<f32>(-0.42, 0.88, 0.15))), 0.0), sharp * 1.4) * vec3<f32>(3.1, 3.3, 3.6);
        let bay2 = pow(max(dot(d, normalize(vec3<f32>(0.45, 0.86, -0.18))), 0.0), sharp * 1.4) * vec3<f32>(2.9, 3.1, 3.4);
        let sodium = pow(max(dot(d, normalize(vec3<f32>(-0.82, 0.22, 0.52))), 0.0), soft) * vec3<f32>(2.2, 1.65, 1.05);
        let cool_wall = pow(max(dot(d, normalize(vec3<f32>(0.8, 0.28, -0.45))), 0.0), soft) * vec3<f32>(0.85, 1.05, 1.35);
        env = hemi + bay1 + bay2 + sodium + cool_wall;
    } else if (preset == 3u) {
        // Dramatic Dark Rim
        let hemi = mix(vec3<f32>(0.025, 0.028, 0.035), vec3<f32>(0.09, 0.10, 0.13), d.y * 0.5 + 0.5);
        let warm_rim = pow(max(dot(d, normalize(vec3<f32>(-0.74, 0.30, -0.58))), 0.0), sharp * 1.5) * vec3<f32>(4.6, 2.65, 1.15);
        let cool_rim = pow(max(dot(d, normalize(vec3<f32>(0.76, 0.36, -0.50))), 0.0), sharp * 1.5) * vec3<f32>(1.45, 2.75, 4.2);
        let top_blade = pow(max(dot(d, normalize(vec3<f32>(0.0, 0.98, 0.18))), 0.0), sharp * 1.8) * vec3<f32>(2.2, 2.25, 2.35);
        let front_kiss = pow(max(dot(d, normalize(vec3<f32>(0.0, 0.18, 0.98))), 0.0), soft) * vec3<f32>(0.65, 0.68, 0.72);
        env = hemi + warm_rim + cool_rim + top_blade + front_kiss;
    } else {
        // Neutral Look-Dev (even light for pure albedo / texture inspection)
        let hemi = mix(vec3<f32>(0.58, 0.59, 0.61), vec3<f32>(0.92, 0.93, 0.95), d.y * 0.5 + 0.5);
        let top = pow(max(dot(d, vec3<f32>(0.0, 1.0, 0.0)), 0.0), soft) * vec3<f32>(0.55);
        env = hemi + top;
    }

    return env * scene.key_light_color.w;
}

fn distribution_ggx(ndh: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

fn geometry_schlick_ggx(ndv: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return ndv / max(ndv * (1.0 - k) + k, 1e-6);
}

fn geometry_smith(ndv: f32, ndl: f32, roughness: f32) -> f32 {
    return geometry_schlick_ggx(ndv, roughness) * geometry_schlick_ggx(ndl, roughness);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    let max_f = max(vec3<f32>(1.0 - roughness), f0);
    return f0 + (max_f - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn eval_direct_light(
    n: vec3<f32>,
    v: vec3<f32>,
    l: vec3<f32>,
    radiance: vec3<f32>,
    albedo: vec3<f32>,
    metallic: f32,
    roughness: f32,
    f0: vec3<f32>,
    clearcoat: f32,
    cc_rough: f32,
) -> vec3<f32> {
    let ndl = max(dot(n, l), 0.0);
    if (ndl <= 0.0) {
        return vec3<f32>(0.0);
    }
    let h = normalize(v + l);
    let ndv = max(dot(n, v), 0.001);
    let ndh = max(dot(n, h), 0.0);
    let vdh = max(dot(v, h), 0.0);

    let d = distribution_ggx(ndh, roughness);
    let g = geometry_smith(ndv, ndl, roughness);
    let f = fresnel_schlick(vdh, f0);

    let spec = (d * g * f) / max(4.0 * ndv * ndl, 0.001);
    let kd = (vec3<f32>(1.0) - f) * (1.0 - metallic);
    var color = (kd * albedo / PI + spec) * radiance * ndl;

    // KHR_materials_clearcoat secondary GGX lobe
    if (clearcoat > 0.001) {
        let d_cc = distribution_ggx(ndh, cc_rough);
        let g_cc = geometry_smith(ndv, ndl, cc_rough);
        let f_cc = fresnel_schlick(vdh, vec3<f32>(0.04));
        let spec_cc = (d_cc * g_cc * f_cc) / max(4.0 * ndv * ndl, 0.001);
        let atten = 1.0 - clearcoat * f_cc.x;
        color = color * atten + spec_cc * clearcoat * radiance * ndl;
    }

    return color;
}

fn compute_shadow(shadow_pos: vec4<f32>, ndl: f32) -> f32 {
    if (scene.flags.x < 0.5) {
        return 1.0;
    }
    let proj = shadow_pos.xyz / shadow_pos.w;
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, -proj.y * 0.5 + 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj.z < 0.0 || proj.z > 1.0) {
        return 1.0;
    }
    let bias = max(0.0018 * (1.0 - ndl), 0.00035);
    let depth = proj.z - bias;
    let texel = 1.0 / 2048.0;

    var acc = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let off = vec2<f32>(f32(x), f32(y)) * texel;
            acc += textureSampleCompare(shadow_map, shadow_sampler, uv + off, depth);
        }
    }
    return acc / 9.0;
}

// Compute tangent-space normal using vertex tangent or screen-space cotangent frame
fn perturb_normal(
    n_geom: vec3<f32>,
    world_pos: vec3<f32>,
    uv: vec2<f32>,
    world_tangent: vec4<f32>,
    map_sample: vec3<f32>,
    scale: f32,
) -> vec3<f32> {
    var map_n = map_sample * 2.0 - vec3<f32>(1.0);
    map_n.x *= scale;
    map_n.y *= scale;
    map_n = normalize(map_n);

    let t_len = length(world_tangent.xyz);
    if (t_len > 0.5) {
        let t = normalize(world_tangent.xyz - n_geom * dot(n_geom, world_tangent.xyz));
        let b = cross(n_geom, t) * world_tangent.w;
        return normalize(t * map_n.x + b * map_n.y + n_geom * map_n.z);
    }

    // Cotangent frame from screen-space derivatives (works even without vertex tangents)
    let dp1 = dpdx(world_pos);
    let dp2 = dpdy(world_pos);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);

    let dp2perp = cross(dp2, n_geom);
    let dp1perp = cross(n_geom, dp1);
    let t = dp2perp * duv1.x + dp1perp * duv2.x;
    let b = dp2perp * duv1.y + dp1perp * duv2.y;
    let invmax = inverseSqrt(max(dot(t, t), dot(b, b)) + 1e-10);
    let t_ortho = t * invmax;
    let b_ortho = b * invmax;
    return normalize(t_ortho * map_n.x + b_ortho * map_n.y + n_geom * map_n.z);
}

// Procedural high-contrast UV Checkerboard
fn uv_checker_color(uv: vec2<f32>) -> vec3<f32> {
    let grid = floor(uv * 16.0);
    let checker = ((i32(grid.x) + i32(grid.y)) & 1) == 0;
    let block = floor(uv * 4.0);
    let q = ((i32(block.x) & 1) + (i32(block.y) & 1) * 2);
    var accent = vec3<f32>(0.76, 0.44, 0.14);
    if (q == 1) { accent = vec3<f32>(0.18, 0.48, 0.68); }
    else if (q == 2) { accent = vec3<f32>(0.28, 0.56, 0.36); }
    else if (q == 3) { accent = vec3<f32>(0.55, 0.32, 0.52); }

    let frac = fract(uv * 16.0);
    let border = step(0.94, max(frac.x, frac.y)) + step(min(frac.x, frac.y), 0.06);
    var base_col = select(accent, vec3<f32>(0.88, 0.87, 0.84), checker);
    if (border > 0.5) {
        base_col *= 0.65;
    }
    return base_col;
}

// Tone mapping operators
fn tonemap_aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn tonemap_agx(val: vec3<f32>) -> vec3<f32> {
    // Troy Sobotka's AgX approximation for accurate highlights & saturated colors
    let agx_mat = mat3x3<f32>(
        vec3<f32>(0.842479062253094, 0.0423282422610123, 0.0423756549057051),
        vec3<f32>(0.0784335999999992, 0.878468636469772, 0.0784336),
        vec3<f32>(0.0792237451477643, 0.0791661274605434, 0.879142973793104)
    );
    let agx_mat_inv = mat3x3<f32>(
        vec3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
        vec3<f32>(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
        vec3<f32>(-0.0990297440797205, -0.0989611768448433, 1.15107367264116)
    );
    var c = agx_mat * max(val, vec3<f32>(1e-6));
    let min_ev = -12.47393;
    let max_ev = 4.026069;
    c = clamp(log2(c), vec3<f32>(min_ev), vec3<f32>(max_ev));
    c = (c - min_ev) / (max_ev - min_ev);

    let x2 = c * c;
    let x4 = x2 * x2;
    c = 15.5 * x4 * x2 - 40.14 * x4 * c + 31.96 * x4 - 6.868 * x2 * c + 0.4298 * x2 + 0.1191 * c - 0.00232;
    c = agx_mat_inv * c;
    return clamp(pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn tonemap_pbr_neutral(color_in: vec3<f32>) -> vec3<f32> {
    var color = max(color_in, vec3<f32>(0.0));
    let start_compression = 0.8 - 0.04;
    let desaturation = 0.15;
    let x = min(color.r, min(color.g, color.b));
    let offset = select(0.04, x - 6.25 * x * x, x < 0.08);
    color -= vec3<f32>(offset);
    let peak = max(color.r, max(color.g, color.b));
    if (peak < start_compression) {
        return color;
    }
    let d = 1.0 - start_compression;
    let new_peak = 1.0 - d * d / (peak + d - start_compression);
    color *= new_peak / peak;
    let g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
    return mix(color, vec3<f32>(new_peak), g);
}

fn apply_tonemap(hdr: vec3<f32>) -> vec3<f32> {
    let exposed = hdr * scene.camera_pos.w;
    let tm = u32(scene.params.w + 0.5);
    if (tm == 0u) {
        return tonemap_agx(exposed);
    } else if (tm == 1u) {
        return tonemap_aces(exposed);
    } else {
        return tonemap_pbr_neutral(exposed);
    }
}

@fragment
fn fs_main(in: VertexOut, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let shading_mode = u32(scene.params.z + 0.5);

    let uv_base = transform_uv(pick_uv(in.uv0, in.uv1, 0u), mat.base_uv_xform, mat.base_uv_rot.x, mat.base_uv_rot.y);
    let uv_norm = transform_uv(pick_uv(in.uv0, in.uv1, 1u), mat.norm_uv_xform, mat.base_uv_rot.z, mat.base_uv_rot.w);
    let uv_mr   = transform_uv(pick_uv(in.uv0, in.uv1, 2u), mat.mr_uv_xform, mat.mr_uv_rot.x, mat.mr_uv_rot.y);
    let uv_em   = transform_uv(pick_uv(in.uv0, in.uv1, 3u), mat.em_uv_xform, mat.mr_uv_rot.z, mat.mr_uv_rot.w);
    let uv_occ  = pick_uv(in.uv0, in.uv1, 4u);
    let uv_cc   = pick_uv(in.uv0, in.uv1, 5u);

    // Base color + vertex color
    var base_color = mat.base_color_factor * in.color;
    if ((mat.flags.x & FLAG_BASE_TEX) != 0u) {
        base_color *= textureSample(base_color_tex, base_color_samp, uv_base);
    }

    // Alpha Mask cutoff
    if (mat.flags.y == 1u && base_color.a < mat.pbr_params.w) {
        discard;
    }

    // Geometric normal + double-sided flip
    var n_geom = normalize(in.world_normal);
    if (!is_front) {
        n_geom = -n_geom;
    }

    // Normal mapping
    var n = n_geom;
    if (shading_mode == 0u && (mat.flags.x & FLAG_NORM_TEX) != 0u) {
        let nmap = textureSample(normal_tex, normal_samp, uv_norm).rgb;
        n = perturb_normal(n_geom, in.world_pos, uv_norm, in.world_tangent, nmap, mat.emissive_factor_strength.w);
    }

    // Normals visualization mode
    if (shading_mode == 2u) {
        let vis = n * 0.5 + vec3<f32>(0.5);
        return vec4<f32>(vis, 1.0);
    }

    // Metallic / Roughness
    var metallic = mat.pbr_params.x;
    var roughness = mat.pbr_params.y;
    if ((mat.flags.x & FLAG_MR_TEX) != 0u) {
        let mr_s = textureSample(mr_tex, mr_samp, uv_mr);
        roughness *= mr_s.g;
        metallic *= mr_s.b;
    }
    roughness = clamp(roughness, 0.045, 1.0);
    metallic = clamp(metallic, 0.0, 1.0);

    // Ambient Occlusion
    var ao = 1.0;
    if ((mat.flags.x & FLAG_OCC_TEX) != 0u) {
        let occ_s = textureSample(occ_tex, occ_samp, uv_occ).r;
        ao = mix(1.0, occ_s, mat.pbr_params.z);
    }

    // Emissive + KHR_materials_emissive_strength
    var emissive = mat.emissive_factor_strength.xyz;
    if ((mat.flags.x & FLAG_EMISSIVE_TEX) != 0u) {
        emissive *= textureSample(emissive_tex, emissive_samp, uv_em).rgb;
    }

    // Clearcoat
    var clearcoat = mat.ext_params.x;
    var cc_rough = clamp(mat.ext_params.y, 0.045, 1.0);
    if ((mat.flags.x & FLAG_CC_TEX) != 0u) {
        clearcoat *= textureSample(clearcoat_tex, clearcoat_samp, uv_cc).r;
    }

    // Transmission + IOR
    var transmission = mat.ext_params.z;
    let ior = max(mat.ext_params.w, 1.0);

    var albedo = base_color.rgb;
    if (shading_mode == 1u) {
        // Sculpt Clay mode
        albedo = vec3<f32>(0.62, 0.61, 0.58);
        metallic = 0.02;
        roughness = 0.62;
        emissive = vec3<f32>(0.0);
        clearcoat = 0.0;
        transmission = 0.0;
        ao = 1.0;
    } else if (shading_mode == 3u) {
        // UV Checker mode
        albedo = uv_checker_color(in.uv0);
        metallic = 0.0;
        roughness = 0.55;
        emissive = vec3<f32>(0.0);
        clearcoat = 0.0;
        transmission = 0.0;
        ao = 1.0;
    }

    // KHR_materials_unlit
    if (shading_mode == 0u && (mat.flags.x & FLAG_UNLIT) != 0u) {
        let out_rgb = apply_tonemap(albedo);
        let alpha = select(1.0, base_color.a, mat.flags.y == 2u);
        return vec4<f32>(out_rgb, alpha);
    }

    let v = normalize(scene.camera_pos.xyz - in.world_pos);
    let ndv = max(dot(n, v), 0.001);

    // Base F0 from IOR (0.04 for IOR 1.5) blended with albedo for metals
    let f0_dielectric = pow((ior - 1.0) / (ior + 1.0), 2.0);
    let f0 = mix(vec3<f32>(f0_dielectric), albedo, metallic);

    // Shadow factor for key light
    let key_dir = normalize(scene.key_light_dir.xyz);
    let key_ndl = max(dot(n, key_dir), 0.0);
    let shadow = compute_shadow(in.shadow_pos, key_ndl);

    // Direct 3-point lighting rig
    var lo = eval_direct_light(
        n, v, key_dir,
        scene.key_light_color.rgb * scene.key_light_dir.w * shadow,
        albedo, metallic, roughness, f0, clearcoat, cc_rough
    );
    lo += eval_direct_light(
        n, v, normalize(scene.fill_light_dir.xyz),
        vec3<f32>(0.84, 0.90, 1.0) * scene.fill_light_dir.w,
        albedo, metallic, roughness, f0, clearcoat, cc_rough
    );
    lo += eval_direct_light(
        n, v, normalize(scene.rim_light_dir.xyz),
        vec3<f32>(1.0, 0.92, 0.82) * scene.rim_light_dir.w,
        albedo, metallic, roughness, f0, clearcoat, cc_rough
    );

    // Analytical HDR Studio IBL (diffuse irradiance + specular prefiltered reflection)
    let r_vec = reflect(-v, n);
    let f_ibl = fresnel_schlick_roughness(ndv, f0, roughness);
    let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
    let irradiance = sample_environment(n, 0.95);
    let spec_env = sample_environment(r_vec, roughness);
    let env_brdf_scale = mix(0.88, 0.42, roughness * roughness);
    var ambient = (kd_ibl * albedo * irradiance + f_ibl * spec_env * env_brdf_scale) * ao;

    // Clearcoat IBL specular reflection
    if (clearcoat > 0.001) {
        let f_cc_ibl = fresnel_schlick_roughness(ndv, vec3<f32>(0.04), cc_rough);
        let cc_env = sample_environment(r_vec, cc_rough);
        ambient = ambient * (1.0 - clearcoat * f_cc_ibl.x) + cc_env * f_cc_ibl * clearcoat * 0.9;
    }

    var hdr = ambient + lo + emissive;
    var final_alpha = select(1.0, base_color.a, mat.flags.y == 2u);

    // KHR_materials_transmission (physical glass transparency + crisp Fresnel reflections)
    if (shading_mode == 0u && transmission > 0.01) {
        let f_glass = fresnel_schlick(ndv, vec3<f32>(f0_dielectric)).x;
        let glass_refl = sample_environment(r_vec, roughness) * (f_glass + 0.12) + lo;
        let tint = albedo * (0.25 + 0.75 * (1.0 - transmission));
        hdr = mix(hdr, glass_refl + tint * 0.18 + emissive, transmission);
        let trans_alpha = clamp(1.0 - transmission * (1.0 - f_glass) * 0.82, 0.14, 1.0);
        final_alpha = min(final_alpha, trans_alpha);
    }

    let ldr = apply_tonemap(hdr);
    return vec4<f32>(ldr, final_alpha);
}
