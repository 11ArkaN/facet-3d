use crate::camera::OrbitCamera;
use crate::model::{
    DecodedImage, LoadedMaterial, LoadedModel, MaterialAlphaMode, TextureSlotRef, Vertex, WrapMode,
};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

pub const MSAA_SAMPLES: u32 = 4;
const SHADOW_MAP_SIZE: u32 = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvPreset {
    Studio = 0,
    Daylight = 1,
    Warehouse = 2,
    Rim = 3,
    Neutral = 4,
}

impl EnvPreset {
    pub const ALL: [EnvPreset; 5] = [
        EnvPreset::Studio,
        EnvPreset::Daylight,
        EnvPreset::Warehouse,
        EnvPreset::Rim,
        EnvPreset::Neutral,
    ];
    pub fn label(self) -> &'static str {
        match self {
            EnvPreset::Studio => "Studio Softbox",
            EnvPreset::Daylight => "Daylight",
            EnvPreset::Warehouse => "Warehouse",
            EnvPreset::Rim => "Dark Rim",
            EnvPreset::Neutral => "Neutral",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgPreset {
    Obsidian,
    Slate,
    Paper,
    Void,
}

impl BgPreset {
    pub const ALL: [BgPreset; 4] = [
        BgPreset::Obsidian,
        BgPreset::Slate,
        BgPreset::Paper,
        BgPreset::Void,
    ];
    pub fn label(self) -> &'static str {
        match self {
            BgPreset::Obsidian => "Obsidian",
            BgPreset::Slate => "Slate",
            BgPreset::Paper => "Paper",
            BgPreset::Void => "Void",
        }
    }
    pub fn linear_rgb(self) -> [f32; 3] {
        let srgb = match self {
            BgPreset::Obsidian => [17.0 / 255.0, 18.0 / 255.0, 21.0 / 255.0],
            BgPreset::Slate => [40.0 / 255.0, 44.0 / 255.0, 52.0 / 255.0],
            BgPreset::Paper => [234.0 / 255.0, 232.0 / 255.0, 225.0 / 255.0],
            BgPreset::Void => [6.0 / 255.0, 7.0 / 255.0, 9.0 / 255.0],
        };
        [
            srgb_to_linear(srgb[0]),
            srgb_to_linear(srgb[1]),
            srgb_to_linear(srgb[2]),
        ]
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadingMode {
    Pbr = 0,
    Clay = 1,
    Normals = 2,
    Uv = 3,
}

impl ShadingMode {
    pub fn label(self) -> &'static str {
        match self {
            ShadingMode::Pbr => "PBR",
            ShadingMode::Clay => "Clay",
            ShadingMode::Normals => "Normals",
            ShadingMode::Uv => "UV",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToneMapping {
    Agx = 0,
    Aces = 1,
    Neutral = 2,
}

impl ToneMapping {
    pub fn label(self) -> &'static str {
        match self {
            ToneMapping::Agx => "AgX",
            ToneMapping::Aces => "ACES",
            ToneMapping::Neutral => "PBR Neutral",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ViewerSettings {
    pub env_preset: EnvPreset,
    pub bg_preset: BgPreset,
    pub shading_mode: ShadingMode,
    pub tone_mapping: ToneMapping,
    pub exposure: f32,
    pub env_intensity: f32,
    pub env_rotation_deg: f32,
    pub show_grid: bool,
    pub show_shadows: bool,
    pub show_bounds: bool,
    pub wireframe_overlay: bool,
    pub auto_rotate: bool,
    pub show_hud: bool,
}

impl Default for ViewerSettings {
    fn default() -> Self {
        Self {
            env_preset: EnvPreset::Studio,
            bg_preset: BgPreset::Obsidian,
            shading_mode: ShadingMode::Pbr,
            tone_mapping: ToneMapping::Agx,
            exposure: 1.05,
            env_intensity: 1.0,
            env_rotation_deg: 0.0,
            show_grid: true,
            show_shadows: true,
            show_bounds: false,
            wireframe_overlay: false,
            auto_rotate: false,
            show_hud: true,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct SceneUniforms {
    view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    key_light_dir: [f32; 4],
    key_light_color: [f32; 4],
    fill_light_dir: [f32; 4],
    rim_light_dir: [f32; 4],
    params: [f32; 4],
    flags: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct MaterialUniforms {
    base_color_factor: [f32; 4],
    emissive_factor_strength: [f32; 4],
    pbr_params: [f32; 4],
    ext_params: [f32; 4],
    flags: [u32; 4],
    base_uv_xform: [f32; 4],
    base_uv_rot: [f32; 4],
    norm_uv_xform: [f32; 4],
    mr_uv_xform: [f32; 4],
    mr_uv_rot: [f32; 4],
    em_uv_xform: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct ShadowUniforms {
    light_view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct LineUniforms {
    view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct GroundUniforms {
    view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct LineVertex {
    position: [f32; 3],
    color: [f32; 4],
}

struct GpuMaterial {
    bind_group: wgpu::BindGroup,
    is_transparent: bool,
    double_sided: bool,
}

struct GpuPrimitive {
    node_index: usize,
    material_index: usize,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    wire_buffer: Option<wgpu::Buffer>,
    wire_vertex_count: u32,
    center: Vec3,
}

pub struct GpuModel {
    materials: Vec<GpuMaterial>,
    primitives: Vec<GpuPrimitive>,
    center: Vec3,
    radius: f32,
}

pub struct SceneRenderer {
    pub target_format: wgpu::TextureFormat,
    width: u32,
    height: u32,

    msaa_color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,

    shadow_view: wgpu::TextureView,
    shadow_uniform_buf: wgpu::Buffer,
    shadow_bind_group: wgpu::BindGroup,
    shadow_pipeline: wgpu::RenderPipeline,

    scene_uniform_buf: wgpu::Buffer,
    scene_bind_group: wgpu::BindGroup,
    material_bgl: wgpu::BindGroupLayout,

    pbr_opaque_cull: wgpu::RenderPipeline,
    pbr_opaque_nocull: wgpu::RenderPipeline,
    pbr_blend_cull: wgpu::RenderPipeline,
    pbr_blend_nocull: wgpu::RenderPipeline,

    ground_uniform_buf: wgpu::Buffer,
    ground_bind_group: wgpu::BindGroup,
    ground_pipeline: wgpu::RenderPipeline,

    line_uniform_buf: wgpu::Buffer,
    line_bind_group: wgpu::BindGroup,
    line_pipeline: wgpu::RenderPipeline,

    grid_buffer: wgpu::Buffer,
    grid_vertex_count: u32,
    bounds_buffer: Option<wgpu::Buffer>,
    highlight_buffer: Option<wgpu::Buffer>,
    last_grid_bg_paper: bool,
    last_grid_radius: f32,

    fallback_white_srgb: wgpu::TextureView,
    fallback_white_linear: wgpu::TextureView,
    fallback_normal: wgpu::TextureView,
    default_sampler: wgpu::Sampler,

    pub gpu_model: Option<GpuModel>,
}

impl SceneRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        let width = width.max(1);
        let height = height.max(1);

        let (msaa_color_view, depth_view) = create_frame_attachments(device, target_format, width, height);

        // Shadow map texture + comparison sampler
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ShadowMap"),
            size: wgpu::Extent3d {
                width: SHADOW_MAP_SIZE,
                height: SHADOW_MAP_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ShadowSampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        // Fallback 1x1 textures
        let fallback_white_srgb = create_solid_texture(device, queue, [255, 255, 255, 255], true);
        let fallback_white_linear = create_solid_texture(device, queue, [255, 255, 255, 255], false);
        let fallback_normal = create_solid_texture(device, queue, [128, 128, 255, 255], false);
        let default_sampler = create_texture_sampler(device, WrapMode::Repeat, WrapMode::Repeat);

        // Bind group layouts
        let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("SceneBGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        let mut mat_entries = vec![wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }];
        for i in 0..6u32 {
            mat_entries.push(wgpu::BindGroupLayoutEntry {
                binding: 1 + i * 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            });
            mat_entries.push(wgpu::BindGroupLayoutEntry {
                binding: 2 + i * 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            });
        }
        let material_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("MaterialBGL"),
            entries: &mat_entries,
        });

        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ShadowBGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let line_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("LineBGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let ground_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GroundBGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        // Uniform buffers + bind groups
        let scene_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("SceneUniforms"),
            size: std::mem::size_of::<SceneUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("SceneBG"),
            layout: &scene_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });

        let shadow_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ShadowUniforms"),
            size: std::mem::size_of::<ShadowUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ShadowBG"),
            layout: &shadow_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: shadow_uniform_buf.as_entire_binding(),
            }],
        });

        let line_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("LineUniforms"),
            size: std::mem::size_of::<LineUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let line_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("LineBG"),
            layout: &line_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: line_uniform_buf.as_entire_binding(),
            }],
        });

        let ground_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GroundUniforms"),
            size: std::mem::size_of::<GroundUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ground_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GroundBG"),
            layout: &ground_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ground_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });

        // Shaders & Pipelines
        let pbr_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("PBRShader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/pbr.wgsl").into()),
        });
        let pbr_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("PBRPipelineLayout"),
            bind_group_layouts: &[&scene_bgl, &material_bgl],
            push_constant_ranges: &[],
        });

        let make_pbr = |cull: Option<wgpu::Face>, blend: bool| -> wgpu::RenderPipeline {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("PBRPipeline"),
                layout: Some(&pbr_layout),
                vertex: wgpu::VertexState {
                    module: &pbr_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[vertex_layout()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &pbr_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: if blend {
                            Some(wgpu::BlendState::ALPHA_BLENDING)
                        } else {
                            Some(wgpu::BlendState::REPLACE)
                        },
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: cull,
                    front_face: wgpu::FrontFace::Ccw,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: !blend,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: MSAA_SAMPLES,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        };

        let pbr_opaque_cull = make_pbr(Some(wgpu::Face::Back), false);
        let pbr_opaque_nocull = make_pbr(None, false);
        let pbr_blend_cull = make_pbr(Some(wgpu::Face::Back), true);
        let pbr_blend_nocull = make_pbr(None, true);

        // Shadow pipeline
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ShadowShader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/shadow.wgsl").into()),
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ShadowPipelineLayout"),
            bind_group_layouts: &[&shadow_bgl],
            push_constant_ranges: &[],
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ShadowPipeline"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        offset: 0,
                        shader_location: 0,
                        format: wgpu::VertexFormat::Float32x3,
                    }],
                }],
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 1.5,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Ground shadow receiver pipeline
        let ground_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GroundShadowShader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/ground_shadow.wgsl").into()),
        });
        let ground_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GroundPipelineLayout"),
            bind_group_layouts: &[&ground_bgl],
            push_constant_ranges: &[],
        });
        let ground_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("GroundPipeline"),
            layout: Some(&ground_layout),
            vertex: wgpu::VertexState {
                module: &ground_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &ground_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        // Line pipeline (grid, bounds, highlight, wireframe)
        let line_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("LineShader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/lines.wgsl").into()),
        });
        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("LinePipelineLayout"),
            bind_group_layouts: &[&line_bgl],
            push_constant_ranges: &[],
        });
        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("LinePipeline"),
            layout: Some(&line_layout),
            vertex: wgpu::VertexState {
                module: &line_shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<LineVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 12,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &line_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        let (grid_buffer, grid_vertex_count) = build_grid_buffer(device, 2.0, false);

        Self {
            target_format,
            width,
            height,
            msaa_color_view,
            depth_view,
            shadow_view,
            shadow_uniform_buf,
            shadow_bind_group,
            shadow_pipeline,
            scene_uniform_buf,
            scene_bind_group,
            material_bgl,
            pbr_opaque_cull,
            pbr_opaque_nocull,
            pbr_blend_cull,
            pbr_blend_nocull,
            ground_uniform_buf,
            ground_bind_group,
            ground_pipeline,
            line_uniform_buf,
            line_bind_group,
            line_pipeline,
            grid_buffer,
            grid_vertex_count,
            bounds_buffer: None,
            highlight_buffer: None,
            last_grid_bg_paper: false,
            last_grid_radius: 2.0,
            fallback_white_srgb,
            fallback_white_linear,
            fallback_normal,
            default_sampler,
            gpu_model: None,
        }
    }

    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if w == self.width && h == self.height {
            return;
        }
        self.width = w;
        self.height = h;
        let (msaa, depth) = create_frame_attachments(device, self.target_format, w, h);
        self.msaa_color_view = msaa;
        self.depth_view = depth;
    }

    pub fn set_highlight_box(&mut self, device: &wgpu::Device, bounds: Option<(Vec3, Vec3)>) {
        self.highlight_buffer = bounds.map(|(min, max)| {
            build_box_buffer(device, min, max, [1.0, 0.48, 0.18, 0.95])
        });
    }

    pub fn upload_model(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, model: &LoadedModel) {
        // Determine which image indices are used as sRGB vs Linear
        let mut srgb_views: Vec<Option<wgpu::TextureView>> = vec![None; model.images.len()];
        let mut linear_views: Vec<Option<wgpu::TextureView>> = vec![None; model.images.len()];

        let mut ensure_view = |idx: usize, srgb: bool| {
            let slot = if srgb { &mut srgb_views[idx] } else { &mut linear_views[idx] };
            if slot.is_none() {
                *slot = Some(upload_rgba_mipmapped(device, queue, &model.images[idx], srgb));
            }
        };

        // Pre-upload referenced textures in their correct color spaces
        for mat in &model.materials {
            if let Some(t) = &mat.base_color_tex {
                if t.image_index < model.images.len() {
                    ensure_view(t.image_index, true);
                }
            }
            if let Some(t) = &mat.emissive_tex {
                if t.image_index < model.images.len() {
                    ensure_view(t.image_index, true);
                }
            }
            for opt in [
                &mat.metallic_roughness_tex,
                &mat.normal_tex,
                &mat.occlusion_tex,
                &mat.clearcoat_tex,
            ] {
                if let Some(t) = opt {
                    if t.image_index < model.images.len() {
                        ensure_view(t.image_index, false);
                    }
                }
            }
        }

        let mut gpu_materials = Vec::with_capacity(model.materials.len());
        for mat in &model.materials {
            gpu_materials.push(self.build_gpu_material(
                device,
                mat,
                &srgb_views,
                &linear_views,
            ));
        }

        let mut gpu_primitives = Vec::with_capacity(model.primitives.len());
        for prim in &model.primitives {
            let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("MeshVB"),
                contents: bytemuck::cast_slice(&prim.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("MeshIB"),
                contents: bytemuck::cast_slice(&prim.indices),
                usage: wgpu::BufferUsages::INDEX,
            });

            gpu_primitives.push(GpuPrimitive {
                node_index: prim.node_index,
                material_index: prim.material_index,
                vertex_buffer,
                index_buffer,
                index_count: prim.indices.len() as u32,
                wire_buffer: None,
                wire_vertex_count: 0,
                center: (prim.bounds_min + prim.bounds_max) * 0.5,
            });
        }

        self.bounds_buffer = Some(build_box_buffer(
            device,
            model.bounds_min,
            model.bounds_max,
            [0.96, 0.62, 0.08, 0.72],
        ));
        self.highlight_buffer = None;

        let (gb, gc) = build_grid_buffer(device, model.radius, self.last_grid_bg_paper);
        self.grid_buffer = gb;
        self.grid_vertex_count = gc;
        self.last_grid_radius = model.radius;

        self.gpu_model = Some(GpuModel {
            materials: gpu_materials,
            primitives: gpu_primitives,
            center: model.center,
            radius: model.radius,
        });
    }

    /// Lazily builds wireframe line buffers only when wireframe overlay is enabled.
    pub fn ensure_wireframes(&mut self, device: &wgpu::Device, model: &LoadedModel) {
        let Some(gpu_model) = &mut self.gpu_model else {
            return;
        };
        if gpu_model
            .primitives
            .first()
            .map(|p| p.wire_buffer.is_some())
            .unwrap_or(true)
        {
            return;
        }
        let wire_color = [0.96, 0.62, 0.08, 0.34];
        for (gp, lp) in gpu_model.primitives.iter_mut().zip(model.primitives.iter()) {
            let mut wire_verts = Vec::with_capacity(lp.indices.len() * 2);
            for tri in lp.indices.chunks_exact(3) {
                let p0 = lp.vertices[tri[0] as usize].position;
                let p1 = lp.vertices[tri[1] as usize].position;
                let p2 = lp.vertices[tri[2] as usize].position;
                wire_verts.push(LineVertex { position: p0, color: wire_color });
                wire_verts.push(LineVertex { position: p1, color: wire_color });
                wire_verts.push(LineVertex { position: p1, color: wire_color });
                wire_verts.push(LineVertex { position: p2, color: wire_color });
                wire_verts.push(LineVertex { position: p2, color: wire_color });
                wire_verts.push(LineVertex { position: p0, color: wire_color });
            }
            gp.wire_vertex_count = wire_verts.len() as u32;
            gp.wire_buffer = Some(device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("WireVB"),
                    contents: bytemuck::cast_slice(&wire_verts),
                    usage: wgpu::BufferUsages::VERTEX,
                },
            ));
        }
    }

    fn build_gpu_material(
        &self,
        device: &wgpu::Device,
        mat: &LoadedMaterial,
        srgb_views: &[Option<wgpu::TextureView>],
        linear_views: &[Option<wgpu::TextureView>],
    ) -> GpuMaterial {
        let mut bitmask = 0u32;
        let mut uv_sets = 0u32;

        #[allow(clippy::too_many_arguments)]
        fn resolve<'a>(
            device: &wgpu::Device,
            slot: &Option<TextureSlotRef>,
            list: &'a [Option<wgpu::TextureView>],
            flag_bit: u32,
            uv_bit: u32,
            fallback: &'a wgpu::TextureView,
            bm: &mut u32,
            uvs: &mut u32,
        ) -> (wgpu::Sampler, &'a wgpu::TextureView) {
            if let Some(s) = slot {
                if let Some(Some(view)) = list.get(s.image_index) {
                    *bm |= 1u32 << flag_bit;
                    if s.tex_coord == 1 {
                        *uvs |= 1u32 << uv_bit;
                    }
                    return (create_texture_sampler(device, s.wrap_s, s.wrap_t), view);
                }
            }
            (create_texture_sampler(device, WrapMode::Repeat, WrapMode::Repeat), fallback)
        }

        let (base_samp, base_view) = resolve(
            device,
            &mat.base_color_tex,
            srgb_views,
            0,
            0,
            &self.fallback_white_srgb,
            &mut bitmask,
            &mut uv_sets,
        );
        let (mr_samp, mr_view) = resolve(
            device,
            &mat.metallic_roughness_tex,
            linear_views,
            1,
            2,
            &self.fallback_white_linear,
            &mut bitmask,
            &mut uv_sets,
        );
        let (norm_samp, norm_view) = resolve(
            device,
            &mat.normal_tex,
            linear_views,
            2,
            1,
            &self.fallback_normal,
            &mut bitmask,
            &mut uv_sets,
        );
        let (occ_samp, occ_view) = resolve(
            device,
            &mat.occlusion_tex,
            linear_views,
            3,
            4,
            &self.fallback_white_linear,
            &mut bitmask,
            &mut uv_sets,
        );
        let (em_samp, em_view) = resolve(
            device,
            &mat.emissive_tex,
            srgb_views,
            4,
            3,
            &self.fallback_white_srgb,
            &mut bitmask,
            &mut uv_sets,
        );
        let (cc_samp, cc_view) = resolve(
            device,
            &mat.clearcoat_tex,
            linear_views,
            5,
            5,
            &self.fallback_white_linear,
            &mut bitmask,
            &mut uv_sets,
        );

        if mat.unlit {
            bitmask |= 1u32 << 8;
        }

        let alpha_mode_u = match mat.alpha_mode {
            MaterialAlphaMode::Opaque => 0u32,
            MaterialAlphaMode::Mask => 1u32,
            MaterialAlphaMode::Blend => 2u32,
        };

        let uv_xf = |slot: &Option<TextureSlotRef>| -> ([f32; 4], f32, f32) {
            if let Some(s) = slot {
                let t = s.transform;
                (
                    [t.offset[0], t.offset[1], t.scale[0], t.scale[1]],
                    t.rotation.cos(),
                    t.rotation.sin(),
                )
            } else {
                ([0.0, 0.0, 1.0, 1.0], 1.0, 0.0)
            }
        };

        let (base_xf, base_c, base_s) = uv_xf(&mat.base_color_tex);
        let (norm_xf, norm_c, norm_s) = uv_xf(&mat.normal_tex);
        let (mr_xf, mr_c, mr_s) = uv_xf(&mat.metallic_roughness_tex);
        let (em_xf, em_c, em_s) = uv_xf(&mat.emissive_tex);

        let uniforms = MaterialUniforms {
            base_color_factor: mat.base_color_factor,
            emissive_factor_strength: [
                mat.emissive_factor[0] * mat.emissive_strength,
                mat.emissive_factor[1] * mat.emissive_strength,
                mat.emissive_factor[2] * mat.emissive_strength,
                mat.normal_scale,
            ],
            pbr_params: [
                mat.metallic_factor,
                mat.roughness_factor,
                mat.occlusion_strength,
                mat.alpha_cutoff,
            ],
            ext_params: [
                mat.clearcoat_factor,
                mat.clearcoat_roughness,
                mat.transmission_factor,
                mat.ior,
            ],
            flags: [bitmask, alpha_mode_u, uv_sets, 0],
            base_uv_xform: base_xf,
            base_uv_rot: [base_c, base_s, norm_c, norm_s],
            norm_uv_xform: norm_xf,
            mr_uv_xform: mr_xf,
            mr_uv_rot: [mr_c, mr_s, em_c, em_s],
            em_uv_xform: em_xf,
        };

        let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("MaterialUniforms"),
            contents: bytemuck::bytes_of(&uniforms),
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("MaterialBG"),
            layout: &self.material_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(base_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&base_samp) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(mr_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&mr_samp) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(norm_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&norm_samp) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(occ_view) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::Sampler(&occ_samp) },
                wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(em_view) },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::Sampler(&em_samp) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(cc_view) },
                wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::Sampler(&cc_samp) },
            ],
        });

        let is_transparent =
            mat.alpha_mode == MaterialAlphaMode::Blend || mat.transmission_factor > 0.01;

        GpuMaterial {
            bind_group,
            is_transparent,
            double_sided: mat.double_sided,
        }
    }

    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        resolve_target: &wgpu::TextureView,
        camera: &OrbitCamera,
        settings: &ViewerSettings,
        node_visibility: &[bool],
    ) {
        let is_paper = settings.bg_preset == BgPreset::Paper;
        let stage_radius = self.gpu_model.as_ref().map(|m| m.radius).unwrap_or(2.0);
        if is_paper != self.last_grid_bg_paper {
            let (gb, gc) = build_grid_buffer(device, stage_radius, is_paper);
            self.grid_buffer = gb;
            self.grid_vertex_count = gc;
            self.last_grid_bg_paper = is_paper;
        }

        let aspect = self.width as f32 / self.height.max(1) as f32;
        let view_proj = camera.view_proj(aspect);
        let eye = camera.eye_position();

        let rot_rad = settings.env_rotation_deg.to_radians();
        let rot_y = Mat4::from_rotation_y(-rot_rad);

        let (key_base, key_int, key_col, fill_int, rim_int) = match settings.env_preset {
            EnvPreset::Studio => (Vec3::new(0.62, 0.92, 0.72), 1.85, [1.0, 0.97, 0.92], 0.45, 0.60),
            EnvPreset::Daylight => (Vec3::new(0.55, 0.86, 0.48), 2.55, [1.0, 0.96, 0.88], 0.60, 0.35),
            EnvPreset::Warehouse => (Vec3::new(0.42, 0.95, 0.55), 1.90, [0.94, 0.97, 1.0], 0.50, 0.55),
            EnvPreset::Rim => (Vec3::new(0.35, 0.72, 0.65), 1.05, [0.98, 0.96, 1.0], 0.22, 1.35),
            EnvPreset::Neutral => (Vec3::new(0.5, 0.85, 0.65), 0.95, [1.0, 1.0, 1.0], 0.70, 0.35),
        };

        let key_dir = rot_y.transform_vector3(key_base).normalize();
        let fill_dir = rot_y.transform_vector3(Vec3::new(-0.78, 0.38, 0.52)).normalize();
        let rim_dir = rot_y.transform_vector3(Vec3::new(-0.15, 0.62, -0.88)).normalize();

        // Shadow orthographic frustum tightly fitted to model bounding sphere
        let center = self.gpu_model.as_ref().map(|m| m.center).unwrap_or(Vec3::ZERO);
        let r = stage_radius.max(0.1);
        let light_pos = center + key_dir * (r * 3.8);
        let light_view = Mat4::look_at_rh(light_pos, center, Vec3::Y);
        let half = r * 1.65;
        let light_proj = Mat4::orthographic_rh(-half, half, -half, half, r * 0.1, r * 10.0);
        let light_view_proj = light_proj * light_view;

        let bg = settings.bg_preset.linear_rgb();

        let scene_u = SceneUniforms {
            view_proj: view_proj.to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            camera_pos: [eye.x, eye.y, eye.z, settings.exposure],
            key_light_dir: [key_dir.x, key_dir.y, key_dir.z, key_int],
            key_light_color: [key_col[0], key_col[1], key_col[2], settings.env_intensity],
            fill_light_dir: [fill_dir.x, fill_dir.y, fill_dir.z, fill_int],
            rim_light_dir: [rim_dir.x, rim_dir.y, rim_dir.z, rim_int],
            params: [
                rot_rad,
                settings.env_preset as u32 as f32,
                settings.shading_mode as u32 as f32,
                settings.tone_mapping as u32 as f32,
            ],
            flags: [
                if settings.show_shadows { 1.0 } else { 0.0 },
                bg[0],
                bg[1],
                bg[2],
            ],
        };
        queue.write_buffer(&self.scene_uniform_buf, 0, bytemuck::bytes_of(&scene_u));

        let shadow_u = ShadowUniforms {
            light_view_proj: light_view_proj.to_cols_array_2d(),
        };
        queue.write_buffer(&self.shadow_uniform_buf, 0, bytemuck::bytes_of(&shadow_u));

        let line_u = LineUniforms {
            view_proj: view_proj.to_cols_array_2d(),
        };
        queue.write_buffer(&self.line_uniform_buf, 0, bytemuck::bytes_of(&line_u));

        let ground_u = GroundUniforms {
            view_proj: view_proj.to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            params: [
                (r * 4.5).max(2.0),
                if is_paper { 0.22 } else { 0.42 },
                if settings.show_shadows && self.gpu_model.is_some() {
                    1.0
                } else {
                    0.0
                },
                0.0,
            ],
        };
        queue.write_buffer(&self.ground_uniform_buf, 0, bytemuck::bytes_of(&ground_u));

        // 1. Shadow depth pass
        if settings.show_shadows {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ShadowPass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if let Some(model) = &self.gpu_model {
                pass.set_pipeline(&self.shadow_pipeline);
                pass.set_bind_group(0, &self.shadow_bind_group, &[]);
                for prim in &model.primitives {
                    if !node_visibility.get(prim.node_index).copied().unwrap_or(true) {
                        continue;
                    }
                    let mat = &model.materials[prim.material_index];
                    if mat.is_transparent {
                        continue;
                    }
                    pass.set_vertex_buffer(0, prim.vertex_buffer.slice(..));
                    pass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..prim.index_count, 0, 0..1);
                }
            }
        }

        // 2. Main 4x MSAA PBR + Grid + Contact Shadow + Transparent pass
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Main3DPass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.msaa_color_view,
                resolve_target: Some(resolve_target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: bg[0] as f64,
                        g: bg[1] as f64,
                        b: bg[2] as f64,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        // Grid
        if settings.show_grid {
            pass.set_pipeline(&self.line_pipeline);
            pass.set_bind_group(0, &self.line_bind_group, &[]);
            pass.set_vertex_buffer(0, self.grid_buffer.slice(..));
            pass.draw(0..self.grid_vertex_count, 0..1);
        }

        // Contact ground shadow receiver
        if settings.show_shadows && self.gpu_model.is_some() {
            pass.set_pipeline(&self.ground_pipeline);
            pass.set_bind_group(0, &self.ground_bind_group, &[]);
            pass.draw(0..6, 0..1);
        }

        if let Some(model) = &self.gpu_model {
            let mut transparent_indices = Vec::new();

            // Opaque pass first
            for (pi, prim) in model.primitives.iter().enumerate() {
                if !node_visibility.get(prim.node_index).copied().unwrap_or(true) {
                    continue;
                }
                let mat = &model.materials[prim.material_index];
                if mat.is_transparent {
                    transparent_indices.push((pi, (prim.center - eye).length_squared()));
                    continue;
                }
                let pipe = if mat.double_sided {
                    &self.pbr_opaque_nocull
                } else {
                    &self.pbr_opaque_cull
                };
                pass.set_pipeline(pipe);
                pass.set_bind_group(0, &self.scene_bind_group, &[]);
                pass.set_bind_group(1, &mat.bind_group, &[]);
                pass.set_vertex_buffer(0, prim.vertex_buffer.slice(..));
                pass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..prim.index_count, 0, 0..1);
            }

            // Transparent & transmissive glass sorted back-to-front
            transparent_indices.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (pi, _) in transparent_indices {
                let prim = &model.primitives[pi];
                let mat = &model.materials[prim.material_index];
                let pipe = if mat.double_sided {
                    &self.pbr_blend_nocull
                } else {
                    &self.pbr_blend_cull
                };
                pass.set_pipeline(pipe);
                pass.set_bind_group(0, &self.scene_bind_group, &[]);
                pass.set_bind_group(1, &mat.bind_group, &[]);
                pass.set_vertex_buffer(0, prim.vertex_buffer.slice(..));
                pass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..prim.index_count, 0, 0..1);
            }

            // Optional wireframe overlay
            if settings.wireframe_overlay {
                pass.set_pipeline(&self.line_pipeline);
                pass.set_bind_group(0, &self.line_bind_group, &[]);
                for prim in &model.primitives {
                    if !node_visibility.get(prim.node_index).copied().unwrap_or(true) {
                        continue;
                    }
                    if let Some(wb) = &prim.wire_buffer {
                        if prim.wire_vertex_count > 0 {
                            pass.set_vertex_buffer(0, wb.slice(..));
                            pass.draw(0..prim.wire_vertex_count, 0..1);
                        }
                    }
                }
            }

            // Bounding box helper
            if settings.show_bounds {
                if let Some(bb) = &self.bounds_buffer {
                    pass.set_pipeline(&self.line_pipeline);
                    pass.set_bind_group(0, &self.line_bind_group, &[]);
                    pass.set_vertex_buffer(0, bb.slice(..));
                    pass.draw(0..24, 0..1);
                }
            }

            // Focused node highlight box
            if let Some(hb) = &self.highlight_buffer {
                pass.set_pipeline(&self.line_pipeline);
                pass.set_bind_group(0, &self.line_bind_group, &[]);
                pass.set_vertex_buffer(0, hb.slice(..));
                pass.draw(0..24, 0..1);
            }
        }
    }

    /// Renders the 3D scene cleanly into an RGBA8 sRGB buffer (no UI overlay)
    /// for PNG screenshot export and automated visual verification.
    pub fn capture_png_rgba(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: &OrbitCamera,
        settings: &ViewerSettings,
        node_visibility: &[bool],
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let w = self.width;
        let h = self.height;

        let out_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ScreenshotTex"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ScreenshotEncoder"),
        });
        self.render(device, queue, &mut encoder, &out_view, camera, settings, node_visibility);

        let bytes_per_pixel = 4u32;
        let unpadded_row = w * bytes_per_pixel;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = unpadded_row.div_ceil(align) * align;

        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ScreenshotReadback"),
            size: (padded_row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &out_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );

        queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| format!("Readback channel error: {e}"))?
            .map_err(|e| format!("GPU buffer map failed: {e}"))?;

        let data = slice.get_mapped_range();
        let is_bgra = matches!(
            self.target_format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let row_start = (y * padded_row) as usize;
            let row = &data[row_start..row_start + unpadded_row as usize];
            if is_bgra {
                for px in row.chunks_exact(4) {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
            } else {
                for px in row.chunks_exact(4) {
                    rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
            }
        }
        drop(data);
        readback.unmap();
        Ok((w, h, rgba))
    }

    #[allow(dead_code)]
    pub fn default_sampler(&self) -> &wgpu::Sampler {
        &self.default_sampler
    }
}

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 12,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 24,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 40,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 48,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 56,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32x4,
            },
        ],
    }
}

fn create_frame_attachments(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> (wgpu::TextureView, wgpu::TextureView) {
    let msaa_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("MsaaColor"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: MSAA_SAMPLES,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("MainDepth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: MSAA_SAMPLES,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    (
        msaa_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        depth_tex.create_view(&wgpu::TextureViewDescriptor::default()),
    )
}

fn create_solid_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    rgba: [u8; 4],
    srgb: bool,
) -> wgpu::TextureView {
    let format = if srgb {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Solid1x1"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn create_texture_sampler(device: &wgpu::Device, wrap_s: WrapMode, wrap_t: WrapMode) -> wgpu::Sampler {
    let conv = |w: WrapMode| match w {
        WrapMode::Repeat => wgpu::AddressMode::Repeat,
        WrapMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        WrapMode::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
    };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("TexSampler"),
        address_mode_u: conv(wrap_s),
        address_mode_v: conv(wrap_t),
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        anisotropy_clamp: 16,
        ..Default::default()
    })
}

/// Uploads a pre-mipmapped RGBA8 texture straight to GPU memory (zero CPU work on main thread).
fn upload_rgba_mipmapped(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    img: &DecodedImage,
    srgb: bool,
) -> wgpu::TextureView {
    let w = img.width.max(1);
    let h = img.height.max(1);
    let mip_levels = img.mips.len().max(1) as u32;
    let format = if srgb {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };

    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(&img.name),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: mip_levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    for (level, (mw, mh, data)) in img.mips.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(*mw * 4),
                rows_per_image: Some(*mh),
            },
            wgpu::Extent3d {
                width: *mw,
                height: *mh,
                depth_or_array_layers: 1,
            },
        );
    }

    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn build_grid_buffer(device: &wgpu::Device, radius: f32, light_bg: bool) -> (wgpu::Buffer, u32) {
    let raw_span = (radius * 4.5).max(1.0);
    let pow10 = 10.0_f32.powf(raw_span.log10().floor());
    let span = (raw_span / pow10).ceil() * pow10;
    let half = span * 0.5;
    let divisions = 20i32;
    let step = span / divisions as f32;

    let major = if light_bg {
        [0.45, 0.44, 0.41, 0.48]
    } else {
        [0.24, 0.27, 0.33, 0.55]
    };
    let minor = if light_bg {
        [0.58, 0.57, 0.54, 0.28]
    } else {
        [0.14, 0.16, 0.20, 0.42]
    };

    let mut verts = Vec::new();
    for i in -10..=10 {
        let p = i as f32 * step;
        if i == 0 {
            continue;
        }
        let col = if i % 5 == 0 { major } else { minor };
        verts.push(LineVertex { position: [-half, -0.0003, p], color: col });
        verts.push(LineVertex { position: [half, -0.0003, p], color: col });
        verts.push(LineVertex { position: [p, -0.0003, -half], color: col });
        verts.push(LineVertex { position: [p, -0.0003, half], color: col });
    }

    // Subtle origin crosshairs (X warm vermilion, Z cool steel blue)
    let x_col = [0.85, 0.40, 0.22, 0.55];
    let z_col = [0.28, 0.52, 0.78, 0.55];
    verts.push(LineVertex { position: [-half, -0.0001, 0.0], color: x_col });
    verts.push(LineVertex { position: [half, -0.0001, 0.0], color: x_col });
    verts.push(LineVertex { position: [0.0, -0.0001, -half], color: z_col });
    verts.push(LineVertex { position: [0.0, -0.0001, half], color: z_col });

    let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("GridVB"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    (buf, verts.len() as u32)
}

fn build_box_buffer(device: &wgpu::Device, min: Vec3, max: Vec3, color: [f32; 4]) -> wgpu::Buffer {
    let corners = [
        [min.x, min.y, min.z],
        [max.x, min.y, min.z],
        [max.x, min.y, max.z],
        [min.x, min.y, max.z],
        [min.x, max.y, min.z],
        [max.x, max.y, min.z],
        [max.x, max.y, max.z],
        [min.x, max.y, max.z],
    ];
    let edges = [
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ];
    let mut verts = Vec::with_capacity(24);
    for (a, b) in edges {
        verts.push(LineVertex { position: corners[a], color });
        verts.push(LineVertex { position: corners[b], color });
    }
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("BoxVB"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    })
}
