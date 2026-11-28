use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};
use gltf::material::AlphaMode;
use gltf::texture::WrappingMode;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv0: [f32; 2],
    pub uv1: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
pub struct UvTransform {
    pub offset: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
}

impl Default for UvTransform {
    fn default() -> Self {
        Self {
            offset: [0.0, 0.0],
            scale: [1.0, 1.0],
            rotation: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapMode {
    Repeat,
    ClampToEdge,
    MirroredRepeat,
}

impl From<WrappingMode> for WrapMode {
    fn from(w: WrappingMode) -> Self {
        match w {
            WrappingMode::ClampToEdge => WrapMode::ClampToEdge,
            WrappingMode::MirroredRepeat => WrapMode::MirroredRepeat,
            WrappingMode::Repeat => WrapMode::Repeat,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TextureSlotRef {
    pub image_index: usize,
    pub tex_coord: u32,
    pub wrap_s: WrapMode,
    pub wrap_t: WrapMode,
    pub transform: UvTransform,
}

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Full precomputed mipmap pyramid (level 0 = full RGBA8, down to 1x1).
    pub mips: Vec<(u32, u32, Vec<u8>)>,
    pub thumb_width: u32,
    pub thumb_height: u32,
    pub thumb_rgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialAlphaMode {
    Opaque,
    Mask,
    Blend,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct LoadedMaterial {
    pub name: String,
    pub base_color_factor: [f32; 4],
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub emissive_factor: [f32; 3],
    pub emissive_strength: f32,
    pub clearcoat_factor: f32,
    pub clearcoat_roughness: f32,
    pub transmission_factor: f32,
    pub ior: f32,
    pub alpha_mode: MaterialAlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub unlit: bool,

    pub base_color_tex: Option<TextureSlotRef>,
    pub metallic_roughness_tex: Option<TextureSlotRef>,
    pub normal_tex: Option<TextureSlotRef>,
    pub occlusion_tex: Option<TextureSlotRef>,
    pub emissive_tex: Option<TextureSlotRef>,
    pub clearcoat_tex: Option<TextureSlotRef>,
    pub clearcoat_roughness_tex: Option<TextureSlotRef>,
    pub transmission_tex: Option<TextureSlotRef>,
}

impl Default for LoadedMaterial {
    fn default() -> Self {
        Self {
            name: "Default PBR".to_string(),
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            metallic_factor: 0.0,
            roughness_factor: 0.7,
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            emissive_factor: [0.0, 0.0, 0.0],
            emissive_strength: 1.0,
            clearcoat_factor: 0.0,
            clearcoat_roughness: 0.0,
            transmission_factor: 0.0,
            ior: 1.5,
            alpha_mode: MaterialAlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            unlit: false,
            base_color_tex: None,
            metallic_roughness_tex: None,
            normal_tex: None,
            occlusion_tex: None,
            emissive_tex: None,
            clearcoat_tex: None,
            clearcoat_roughness_tex: None,
            transmission_tex: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedPrimitive {
    pub node_index: usize,
    pub material_index: usize,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct SceneNodeInfo {
    pub id: usize,
    pub name: String,
    pub depth: usize,
    pub visible: bool,
    pub is_mesh: bool,
    pub triangles: usize,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub has_bounds: bool,
    pub children: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct TextureCatalogEntry {
    pub image_index: usize,
    pub slot_label: String,
    pub material_name: String,
    pub width: u32,
    pub height: u32,
    pub is_srgb: bool,
}

#[derive(Debug, Clone)]
pub struct ModelStats {
    pub file_name: String,
    pub file_path: PathBuf,
    pub file_size_bytes: u64,
    pub format_label: String,
    pub generator: Option<String>,
    pub extensions_used: Vec<String>,
    pub triangles: usize,
    pub vertices: usize,
    pub meshes: usize,
    pub nodes: usize,
    pub materials: usize,
    pub textures: usize,
    pub width: f32,
    pub height: f32,
    pub depth: f32,
    pub load_time_ms: u64,
}

#[derive(Debug, Clone)]
pub struct SiblingModel {
    pub path: PathBuf,
    pub name: String,
    pub size_bytes: u64,
}

pub struct LoadedModel {
    pub stats: ModelStats,
    pub images: Vec<DecodedImage>,
    pub materials: Vec<LoadedMaterial>,
    pub primitives: Vec<LoadedPrimitive>,
    pub nodes: Vec<SceneNodeInfo>,
    pub texture_catalog: Vec<TextureCatalogEntry>,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub center: Vec3,
    pub radius: f32,
}

pub(crate) fn build_mip_chain(w: u32, h: u32, level0: Vec<u8>) -> Vec<(u32, u32, Vec<u8>)> {
    let w = w.max(1);
    let h = h.max(1);
    let mip_levels = (w.max(h) as f32).log2().floor() as usize + 1;
    let mut mips = Vec::with_capacity(mip_levels);
    mips.push((w, h, level0));

    for _ in 1..mip_levels {
        let (cur_w, cur_h, cur_data) = mips.last().unwrap();
        let cur_w = *cur_w;
        let cur_h = *cur_h;
        let next_w = (cur_w / 2).max(1);
        let next_h = (cur_h / 2).max(1);
        let mut next_data = vec![0u8; (next_w * next_h * 4) as usize];

        let w_even = cur_w >= 2;
        let h_even = cur_h >= 2;
        for y in 0..next_h {
            let sy0 = y * 2;
            let sy1 = if h_even { (sy0 + 1).min(cur_h - 1) } else { sy0 };
            let row0 = (sy0 * cur_w * 4) as usize;
            let row1 = (sy1 * cur_w * 4) as usize;
            let dst_row = (y * next_w * 4) as usize;
            for x in 0..next_w {
                let sx0 = (x * 2 * 4) as usize;
                let sx1 = if w_even {
                    (((x * 2 + 1).min(cur_w - 1)) * 4) as usize
                } else {
                    sx0
                };
                let i00 = row0 + sx0;
                let i10 = row0 + sx1;
                let i01 = row1 + sx0;
                let i11 = row1 + sx1;
                let dst = dst_row + (x * 4) as usize;
                next_data[dst] = ((cur_data[i00] as u32
                    + cur_data[i10] as u32
                    + cur_data[i01] as u32
                    + cur_data[i11] as u32
                    + 2)
                    >> 2) as u8;
                next_data[dst + 1] = ((cur_data[i00 + 1] as u32
                    + cur_data[i10 + 1] as u32
                    + cur_data[i01 + 1] as u32
                    + cur_data[i11 + 1] as u32
                    + 2)
                    >> 2) as u8;
                next_data[dst + 2] = ((cur_data[i00 + 2] as u32
                    + cur_data[i10 + 2] as u32
                    + cur_data[i01 + 2] as u32
                    + cur_data[i11 + 2] as u32
                    + 2)
                    >> 2) as u8;
                next_data[dst + 3] = ((cur_data[i00 + 3] as u32
                    + cur_data[i10 + 3] as u32
                    + cur_data[i01 + 3] as u32
                    + cur_data[i11 + 3] as u32
                    + 2)
                    >> 2) as u8;
            }
        }
        mips.push((next_w, next_h, next_data));
    }
    mips
}

pub(crate) fn decode_raw_image_bytes(bytes: &[u8], idx: usize, name: Option<String>) -> DecodedImage {
    let decoded = image::load_from_memory(bytes)
        .map(|im| im.to_rgba8())
        .unwrap_or_else(|_| image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 255, 255])));
    let (w, h) = decoded.dimensions();
    let rgba = decoded.into_raw();
    let mips = build_mip_chain(w, h, rgba);
    // Pick the mip level closest to <=256px for a free instant thumbnail!
    let (thumb_width, thumb_height, thumb_rgba) = mips
        .iter()
        .find(|(mw, mh, _)| (*mw).max(*mh) <= 256)
        .cloned()
        .unwrap_or_else(|| mips.last().unwrap().clone());

    DecodedImage {
        name: name
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Texture_{idx}")),
        width: w,
        height: h,
        mips,
        thumb_width,
        thumb_height,
        thumb_rgba,
    }
}

fn decode_data_uri(uri: &str) -> Option<Vec<u8>> {
    let rest = uri.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    if !meta.ends_with(";base64") {
        return None;
    }
    // Lightweight inline base64 decoder (zero extra crate dependency)
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in data.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | val as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

fn decode_all_images_parallel(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    base_dir: Option<&Path>,
) -> Vec<DecodedImage> {
    enum RawImgSource<'a> {
        Slice(&'a [u8]),
        Owned(Vec<u8>),
    }

    let mut jobs: Vec<(usize, Option<String>, RawImgSource<'_>)> = Vec::new();
    for (idx, img) in doc.images().enumerate() {
        let name = img.name().map(|s| s.to_string());
        let src = match img.source() {
            gltf::image::Source::View { view, .. } => {
                let b_idx = view.buffer().index();
                let start = view.offset();
                let end = start + view.length();
                if let Some(buf) = buffers.get(b_idx) {
                    if end <= buf.len() {
                        RawImgSource::Slice(&buf[start..end])
                    } else {
                        RawImgSource::Owned(Vec::new())
                    }
                } else {
                    RawImgSource::Owned(Vec::new())
                }
            }
            gltf::image::Source::Uri { uri, .. } => {
                if uri.starts_with("data:") {
                    RawImgSource::Owned(decode_data_uri(uri).unwrap_or_default())
                } else if let Some(dir) = base_dir {
                    let full = dir.join(uri);
                    RawImgSource::Owned(fs::read(full).unwrap_or_default())
                } else {
                    RawImgSource::Owned(Vec::new())
                }
            }
        };
        jobs.push((idx, name, src));
    }

    if jobs.len() <= 1 {
        return jobs
            .into_iter()
            .map(|(idx, name, src)| {
                let bytes: &[u8] = match &src {
                    RawImgSource::Slice(s) => s,
                    RawImgSource::Owned(v) => v,
                };
                decode_raw_image_bytes(bytes, idx, name)
            })
            .collect();
    }

    // Decode all embedded/external PNG/JPEG/WebP textures AND generate mip pyramids in parallel!
    let mut results: Vec<Option<DecodedImage>> = vec![None; jobs.len()];
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(jobs.len());
        for (idx, name, src) in &jobs {
            let idx = *idx;
            let name = name.clone();
            let bytes: &[u8] = match src {
                RawImgSource::Slice(sl) => sl,
                RawImgSource::Owned(v) => v,
            };
            handles.push(s.spawn(move || (idx, decode_raw_image_bytes(bytes, idx, name))));
        }
        for h in handles {
            if let Ok((idx, decoded)) = h.join() {
                results[idx] = Some(decoded);
            }
        }
    });

    results
        .into_iter()
        .enumerate()
        .map(|(i, opt)| {
            opt.unwrap_or_else(|| decode_raw_image_bytes(&[], i, None))
        })
        .collect()
}

fn extract_uv_transform(t: Option<gltf::texture::TextureTransform<'_>>) -> UvTransform {
    match t {
        Some(tr) => UvTransform {
            offset: tr.offset(),
            scale: tr.scale(),
            rotation: tr.rotation(),
        },
        None => UvTransform::default(),
    }
}

fn slot_from_info(info: gltf::texture::Info<'_>) -> TextureSlotRef {
    let tex = info.texture();
    let sampler = tex.sampler();
    TextureSlotRef {
        image_index: tex.source().index(),
        tex_coord: info.tex_coord(),
        wrap_s: sampler.wrap_s().into(),
        wrap_t: sampler.wrap_t().into(),
        transform: extract_uv_transform(info.texture_transform()),
    }
}

fn uv_transform_from_json(val: Option<&serde_json::Value>) -> UvTransform {
    let Some(obj) = val.and_then(|v| v.as_object()) else {
        return UvTransform::default();
    };
    let offset = obj
        .get("offset")
        .and_then(|v| v.as_array())
        .filter(|a| a.len() >= 2)
        .map(|a| {
            [
                a[0].as_f64().unwrap_or(0.0) as f32,
                a[1].as_f64().unwrap_or(0.0) as f32,
            ]
        })
        .unwrap_or([0.0, 0.0]);
    let scale = obj
        .get("scale")
        .and_then(|v| v.as_array())
        .filter(|a| a.len() >= 2)
        .map(|a| {
            [
                a[0].as_f64().unwrap_or(1.0) as f32,
                a[1].as_f64().unwrap_or(1.0) as f32,
            ]
        })
        .unwrap_or([1.0, 1.0]);
    let rotation = obj
        .get("rotation")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0) as f32;
    UvTransform {
        offset,
        scale,
        rotation,
    }
}

fn slot_from_normal(info: gltf::material::NormalTexture<'_>) -> TextureSlotRef {
    let tex = info.texture();
    let sampler = tex.sampler();
    TextureSlotRef {
        image_index: tex.source().index(),
        tex_coord: info.tex_coord(),
        wrap_s: sampler.wrap_s().into(),
        wrap_t: sampler.wrap_t().into(),
        transform: uv_transform_from_json(info.extension_value("KHR_texture_transform")),
    }
}

fn slot_from_occlusion(info: gltf::material::OcclusionTexture<'_>) -> TextureSlotRef {
    let tex = info.texture();
    let sampler = tex.sampler();
    TextureSlotRef {
        image_index: tex.source().index(),
        tex_coord: info.tex_coord(),
        wrap_s: sampler.wrap_s().into(),
        wrap_t: sampler.wrap_t().into(),
        transform: uv_transform_from_json(info.extension_value("KHR_texture_transform")),
    }
}

fn slot_from_ext_json(
    doc: &gltf::Document,
    val: Option<&serde_json::Value>,
) -> Option<TextureSlotRef> {
    let obj = val?.as_object()?;
    let tex_idx = obj.get("index")?.as_u64()? as usize;
    let tex_coord = obj.get("texCoord").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let tex = doc.textures().nth(tex_idx)?;
    let sampler = tex.sampler();
    Some(TextureSlotRef {
        image_index: tex.source().index(),
        tex_coord,
        wrap_s: sampler.wrap_s().into(),
        wrap_t: sampler.wrap_t().into(),
        transform: UvTransform::default(),
    })
}

pub fn load_model(path: &Path) -> Result<LoadedModel, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "fbx" => crate::fbx_loader::load_fbx_model(path),
        "glb" | "gltf" => load_gltf_model(path),
        _ => Err(format!("Unsupported 3D model format: .{ext}")),
    }
}

pub fn load_gltf_model(path: &Path) -> Result<LoadedModel, String> {
    let t0 = Instant::now();
    let meta = fs::metadata(path).map_err(|e| format!("Cannot read file metadata: {e}"))?;

    let gltf_file = gltf::Gltf::open(path).map_err(|e| format!("Failed to open glTF/GLB: {e}"))?;
    let base_dir = path.parent();
    let buffers = gltf::import_buffers(&gltf_file.document, base_dir, gltf_file.blob)
        .map_err(|e| format!("Failed reading glTF buffers: {e}"))?;
    let doc = gltf_file.document;

    let gltf_version = doc.as_json().asset.version.clone();
    let generator = doc.as_json().asset.generator.clone();
    let extensions_used: Vec<String> = doc.extensions_used().map(|s| s.to_string()).collect();

    // Decode all embedded/external images + mip pyramids concurrently across CPU cores
    let images = decode_all_images_parallel(&doc, &buffers, base_dir);

    // Parse all materials + extensions
    let mut materials = Vec::new();
    let mut texture_catalog = Vec::new();
    let mut seen_catalog: HashMap<(usize, String), ()> = HashMap::new();

    for (idx, mat) in doc.materials().enumerate() {
        let pbr = mat.pbr_metallic_roughness();
        let name = mat
            .name()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Material {}", idx + 1));

        let base_color_tex = pbr.base_color_texture().map(slot_from_info);
        let metallic_roughness_tex = pbr.metallic_roughness_texture().map(slot_from_info);
        let normal_tex = mat.normal_texture().map(slot_from_normal);
        let normal_scale = mat.normal_texture().map(|n| n.scale()).unwrap_or(1.0);
        let occlusion_tex = mat.occlusion_texture().map(slot_from_occlusion);
        let occlusion_strength = mat.occlusion_texture().map(|o| o.strength()).unwrap_or(1.0);
        let emissive_tex = mat.emissive_texture().map(slot_from_info);
        let emissive_strength = mat.emissive_strength().unwrap_or(1.0);

        // KHR_materials_clearcoat (parsed from raw extension JSON)
        let mut clearcoat_factor = 0.0_f32;
        let mut clearcoat_roughness = 0.0_f32;
        let mut clearcoat_tex = None;
        let mut clearcoat_roughness_tex = None;
        if let Some(cc) = mat.extension_value("KHR_materials_clearcoat") {
            clearcoat_factor = cc
                .get("clearcoatFactor")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as f32;
            clearcoat_roughness = cc
                .get("clearcoatRoughnessFactor")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as f32;
            clearcoat_tex = slot_from_ext_json(&doc, cc.get("clearcoatTexture"));
            clearcoat_roughness_tex =
                slot_from_ext_json(&doc, cc.get("clearcoatRoughnessTexture"));
        }

        // KHR_materials_transmission + KHR_materials_ior
        let (transmission_factor, transmission_tex) = match mat.transmission() {
            Some(tr) => (
                tr.transmission_factor(),
                tr.transmission_texture().map(slot_from_info),
            ),
            None => (0.0, None),
        };
        let ior = mat.ior().unwrap_or(1.5);

        let alpha_mode = match mat.alpha_mode() {
            AlphaMode::Opaque => MaterialAlphaMode::Opaque,
            AlphaMode::Mask => MaterialAlphaMode::Mask,
            AlphaMode::Blend => MaterialAlphaMode::Blend,
        };
        let alpha_cutoff = mat.alpha_cutoff().unwrap_or(0.5);

        // Catalog textures for the inspector gallery
        let mut add_cat = |slot_opt: &Option<TextureSlotRef>, label: &str, is_srgb: bool| {
            if let Some(slot) = slot_opt {
                if let Some(im) = images.get(slot.image_index) {
                    let key = (slot.image_index, label.to_string());
                    if seen_catalog.insert(key, ()).is_none() {
                        texture_catalog.push(TextureCatalogEntry {
                            image_index: slot.image_index,
                            slot_label: label.to_string(),
                            material_name: name.clone(),
                            width: im.width,
                            height: im.height,
                            is_srgb,
                        });
                    }
                }
            }
        };
        add_cat(&base_color_tex, "Base Color", true);
        add_cat(&normal_tex, "Normal", false);
        add_cat(&metallic_roughness_tex, "Metallic/Roughness", false);
        add_cat(&occlusion_tex, "Occlusion", false);
        add_cat(&emissive_tex, "Emissive", true);
        add_cat(&clearcoat_tex, "Clearcoat", false);
        add_cat(&clearcoat_roughness_tex, "Clearcoat Roughness", false);
        add_cat(&transmission_tex, "Transmission", false);

        materials.push(LoadedMaterial {
            name,
            base_color_factor: pbr.base_color_factor(),
            metallic_factor: pbr.metallic_factor(),
            roughness_factor: pbr.roughness_factor(),
            normal_scale,
            occlusion_strength,
            emissive_factor: mat.emissive_factor(),
            emissive_strength,
            clearcoat_factor,
            clearcoat_roughness,
            transmission_factor,
            ior,
            alpha_mode,
            alpha_cutoff,
            double_sided: mat.double_sided(),
            unlit: mat.unlit(),
            base_color_tex,
            metallic_roughness_tex,
            normal_tex,
            occlusion_tex,
            emissive_tex,
            clearcoat_tex,
            clearcoat_roughness_tex,
            transmission_tex,
        });
    }

    // Ensure a fallback material exists for primitives without material index
    let default_mat_idx = materials.len();
    materials.push(LoadedMaterial::default());

    let mut primitives = Vec::new();
    let mut nodes = Vec::new();
    let mut total_tris = 0usize;
    let mut total_verts = 0usize;
    let mut mesh_count = 0usize;
    let mut global_min = Vec3::splat(f32::INFINITY);
    let mut global_max = Vec3::splat(f32::NEG_INFINITY);

    #[allow(clippy::too_many_arguments)]
    fn visit_node(
        node: &gltf::Node<'_>,
        parent_world: Mat4,
        depth: usize,
        buffers: &[gltf::buffer::Data],
        default_mat_idx: usize,
        primitives: &mut Vec<LoadedPrimitive>,
        nodes: &mut Vec<SceneNodeInfo>,
        total_tris: &mut usize,
        total_verts: &mut usize,
        mesh_count: &mut usize,
        global_min: &mut Vec3,
        global_max: &mut Vec3,
    ) -> usize {
        let local = Mat4::from_cols_array_2d(&node.transform().matrix());
        let world = parent_world * local;
        let det = world.determinant();
        let flip_winding = det < 0.0;
        let normal_mat = Mat3::from_mat4(world).inverse().transpose();

        let my_id = nodes.len();
        let name = node
            .name()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                if node.mesh().is_some() {
                    format!("Mesh_{my_id}")
                } else {
                    format!("Node_{my_id}")
                }
            });

        nodes.push(SceneNodeInfo {
            id: my_id,
            name,
            depth,
            visible: true,
            is_mesh: node.mesh().is_some(),
            triangles: 0,
            bounds_min: Vec3::splat(f32::INFINITY),
            bounds_max: Vec3::splat(f32::NEG_INFINITY),
            has_bounds: false,
            children: Vec::new(),
        });

        let mut node_tris = 0usize;
        let mut node_min = Vec3::splat(f32::INFINITY);
        let mut node_max = Vec3::splat(f32::NEG_INFINITY);

        if let Some(mesh) = node.mesh() {
            *mesh_count += 1;
            for prim in mesh.primitives() {
                if prim.mode() != gltf::mesh::Mode::Triangles {
                    continue;
                }
                let reader = prim.reader(|b| Some(&buffers[b.index()]));
                let Some(pos_iter) = reader.read_positions() else {
                    continue;
                };
                let raw_positions: Vec<[f32; 3]> = pos_iter.collect();
                if raw_positions.is_empty() {
                    continue;
                }

                let raw_normals: Option<Vec<[f32; 3]>> = reader.read_normals().map(|it| it.collect());
                let raw_tangents: Option<Vec<[f32; 4]>> =
                    reader.read_tangents().map(|it| it.collect());
                let raw_uv0: Option<Vec<[f32; 2]>> =
                    reader.read_tex_coords(0).map(|tc| tc.into_f32().collect());
                let raw_uv1: Option<Vec<[f32; 2]>> =
                    reader.read_tex_coords(1).map(|tc| tc.into_f32().collect());
                let raw_colors: Option<Vec<[f32; 4]>> =
                    reader.read_colors(0).map(|c| c.into_rgba_f32().collect());

                let mut indices: Vec<u32> = match reader.read_indices() {
                    Some(idx) => idx.into_u32().collect(),
                    None => (0..raw_positions.len() as u32).collect(),
                };
                if indices.len() < 3 {
                    continue;
                }
                if flip_winding {
                    for tri in indices.chunks_exact_mut(3) {
                        tri.swap(1, 2);
                    }
                }

                let mut vertices = Vec::with_capacity(raw_positions.len());
                let mut prim_min = Vec3::splat(f32::INFINITY);
                let mut prim_max = Vec3::splat(f32::NEG_INFINITY);

                for i in 0..raw_positions.len() {
                    let p = world.transform_point3(Vec3::from(raw_positions[i]));
                    prim_min = prim_min.min(p);
                    prim_max = prim_max.max(p);

                    let n = if let Some(ns) = &raw_normals {
                        (normal_mat * Vec3::from(ns[i])).normalize_or_zero()
                    } else {
                        Vec3::ZERO
                    };

                    let t = if let Some(ts) = &raw_tangents {
                        let tv = ts[i];
                        let dir = (Mat3::from_mat4(world) * Vec3::new(tv[0], tv[1], tv[2]))
                            .normalize_or_zero();
                        let sign = if flip_winding { -tv[3] } else { tv[3] };
                        [dir.x, dir.y, dir.z, sign]
                    } else {
                        [0.0, 0.0, 0.0, 1.0]
                    };

                    let uv0 = raw_uv0.as_ref().map(|u| u[i]).unwrap_or([0.0, 0.0]);
                    let uv1 = raw_uv1.as_ref().map(|u| u[i]).unwrap_or(uv0);
                    let color = raw_colors
                        .as_ref()
                        .map(|c| c[i])
                        .unwrap_or([1.0, 1.0, 1.0, 1.0]);

                    vertices.push(Vertex {
                        position: p.to_array(),
                        normal: n.to_array(),
                        tangent: t,
                        uv0,
                        uv1,
                        color,
                    });
                }

                // Compute smooth normals if the glTF omitted them
                if raw_normals.is_none() {
                    let mut accum = vec![Vec3::ZERO; vertices.len()];
                    for tri in indices.chunks_exact(3) {
                        let i0 = tri[0] as usize;
                        let i1 = tri[1] as usize;
                        let i2 = tri[2] as usize;
                        if i0 < vertices.len() && i1 < vertices.len() && i2 < vertices.len() {
                            let p0 = Vec3::from(vertices[i0].position);
                            let p1 = Vec3::from(vertices[i1].position);
                            let p2 = Vec3::from(vertices[i2].position);
                            let fnrm = (p1 - p0).cross(p2 - p0);
                            accum[i0] += fnrm;
                            accum[i1] += fnrm;
                            accum[i2] += fnrm;
                        }
                    }
                    for (v, n) in vertices.iter_mut().zip(accum.into_iter()) {
                        let unit = if n.length_squared() > 1e-12 {
                            n.normalize()
                        } else {
                            Vec3::Y
                        };
                        v.normal = unit.to_array();
                    }
                }

                let tris = indices.len() / 3;
                node_tris += tris;
                *total_tris += tris;
                *total_verts += vertices.len();
                node_min = node_min.min(prim_min);
                node_max = node_max.max(prim_max);
                *global_min = global_min.min(prim_min);
                *global_max = global_max.max(prim_max);

                let material_index = prim.material().index().unwrap_or(default_mat_idx);

                primitives.push(LoadedPrimitive {
                    node_index: my_id,
                    material_index,
                    vertices,
                    indices,
                    bounds_min: prim_min,
                    bounds_max: prim_max,
                });
            }
        }

        let mut child_ids = Vec::new();
        for child in node.children() {
            let cid = visit_node(
                &child,
                world,
                depth + 1,
                buffers,
                default_mat_idx,
                primitives,
                nodes,
                total_tris,
                total_verts,
                mesh_count,
                global_min,
                global_max,
            );
            child_ids.push(cid);
            if nodes[cid].has_bounds {
                node_min = node_min.min(nodes[cid].bounds_min);
                node_max = node_max.max(nodes[cid].bounds_max);
            }
            node_tris += nodes[cid].triangles;
        }

        let has_bounds = node_min.x.is_finite() && node_max.x.is_finite();
        nodes[my_id].triangles = node_tris;
        nodes[my_id].bounds_min = node_min;
        nodes[my_id].bounds_max = node_max;
        nodes[my_id].has_bounds = has_bounds;
        nodes[my_id].children = child_ids;

        my_id
    }

    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        for root in scene.nodes() {
            visit_node(
                &root,
                Mat4::IDENTITY,
                0,
                &buffers,
                default_mat_idx,
                &mut primitives,
                &mut nodes,
                &mut total_tris,
                &mut total_verts,
                &mut mesh_count,
                &mut global_min,
                &mut global_max,
            );
        }
    }

    // Center horizontally at X=0, Z=0 and place bottom squarely on Y=0
    let (raw_w, raw_h, raw_d, offset) = if global_min.x.is_finite() && global_max.x.is_finite() {
        let size = global_max - global_min;
        let cx = (global_min.x + global_max.x) * 0.5;
        let cz = (global_min.z + global_max.z) * 0.5;
        let offset = Vec3::new(-cx, -global_min.y, -cz);
        (size.x, size.y, size.z, offset)
    } else {
        global_min = Vec3::new(-0.5, 0.0, -0.5);
        global_max = Vec3::new(0.5, 1.0, 0.5);
        (0.0, 0.0, 0.0, Vec3::ZERO)
    };

    if offset != Vec3::ZERO {
        for prim in &mut primitives {
            for v in &mut prim.vertices {
                v.position[0] += offset.x;
                v.position[1] += offset.y;
                v.position[2] += offset.z;
            }
            prim.bounds_min += offset;
            prim.bounds_max += offset;
        }
        for n in &mut nodes {
            if n.has_bounds {
                n.bounds_min += offset;
                n.bounds_max += offset;
            }
        }
        global_min += offset;
        global_max += offset;
    }

    let center = (global_min + global_max) * 0.5;
    let radius = ((global_max - global_min) * 0.5).length().max(0.05);

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "model.glb".to_string());

    let stats = ModelStats {
        file_name,
        file_path: path.to_path_buf(),
        file_size_bytes: meta.len(),
        format_label: format!("glTF {gltf_version}"),
        generator,
        extensions_used,
        triangles: total_tris,
        vertices: total_verts,
        meshes: mesh_count,
        nodes: nodes.len(),
        materials: materials.len().saturating_sub(1),
        textures: images.len(),
        width: raw_w,
        height: raw_h,
        depth: raw_d,
        load_time_ms: t0.elapsed().as_millis() as u64,
    };

    Ok(LoadedModel {
        stats,
        images,
        materials,
        primitives,
        nodes,
        texture_catalog,
        bounds_min: global_min,
        bounds_max: global_max,
        center,
        radius,
    })
}

pub fn list_sibling_models(path: &Path) -> Vec<SiblingModel> {
    let dir = if path.is_dir() {
        path
    } else {
        match path.parent() {
            Some(p) => p,
            None => return Vec::new(),
        }
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let ep = entry.path();
        if ep.is_file() && is_model_path(&ep) {
            let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let name = ep
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            out.push(SiblingModel {
                path: ep,
                name,
                size_bytes,
            });
        }
    }
    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out
}

pub fn is_model_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "glb" | "gltf" | "fbx"))
        .unwrap_or(false)
}

#[allow(dead_code)]
pub fn _keep_vec_imports() -> (Vec2, Vec4) {
    (Vec2::ZERO, Vec4::ZERO)
}
