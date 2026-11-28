struct ShadowUniforms {
    light_view_proj: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> shadow: ShadowUniforms;

struct VertexIn {
    @location(0) position: vec3<f32>,
};

@vertex
fn vs_main(v: VertexIn) -> @builtin(position) vec4<f32> {
    return shadow.light_view_proj * vec4<f32>(v.position, 1.0);
}
