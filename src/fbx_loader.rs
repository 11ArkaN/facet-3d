use crate::model::{
    build_mip_chain, decode_raw_image_bytes, DecodedImage, LoadedMaterial, LoadedModel,
    LoadedPrimitive, MaterialAlphaMode, ModelStats, SceneNodeInfo, TextureCatalogEntry,
    TextureSlotRef, UvTransform, Vertex, WrapMode,
};
use glam::{Mat3, Mat4, Vec3, Vec4};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

fn mat4_from_ufbx(m: &ufbx::Matrix) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(m.m00 as f32, m.m10 as f32, m.m20 as f32, 0.0),
        Vec4::new(m.m01 as f32, m.m11 as f32, m.m21 as f32, 0.0),
        Vec4::new(m.m02 as f32, m.m12 as f32, m.m22 as f32, 0.0),
        Vec4::new(m.m03 as f32, m.m13 as f32, m.m23 as f32, 1.0),
    )
}

fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn convert_wrap(w: ufbx::WrapMode) -> WrapMode {
    match w {
        ufbx::WrapMode::Clamp => WrapMode::ClampToEdge,
        ufbx::WrapMode::Repeat => WrapMode::Repeat,
    }
}

fn resolve_file_texture<'a>(tex: &'a ufbx::Texture) -> &'a ufbx::Texture {
    if tex.has_file || !tex.content.is_empty() {
        return tex;
    }
    if let Some(first) = tex.file_textures.first() {
        return first;
    }
    if let Some(layer) = tex.layers.first() {
        return resolve_file_texture(&layer.texture);
    }
    tex
}

fn load_texture_bytes(tex: &ufbx::Texture, base_dir: Option<&Path>) -> Option<Vec<u8>> {
    let ftex = resolve_file_texture(tex);
    if !ftex.content.is_empty() {
        return Some(ftex.content.to_vec());
    }
    if let Some(video) = &ftex.video {
        if !video.content.is_empty() {
            return Some(video.content.to_vec());
        }
    }

    // Try resolved filename from ufbx first
    let candidates: [&str; 3] = [
        &ftex.filename,
        &ftex.relative_filename,
        &ftex.absolute_filename,
    ];
    for cand in candidates {
        if cand.is_empty() {
            continue;
        }
        let p = Path::new(cand);
        if p.is_file() {
            if let Ok(b) = fs::read(p) {
                return Some(b);
            }
        }
        if let Some(dir) = base_dir {
            let joined = dir.join(cand);
            if joined.is_file() {
                if let Ok(b) = fs::read(joined) {
                    return Some(b);
                }
            }
        }
    }

    // Fallback: search by filename in FBX directory and common texture subfolders
    if let Some(dir) = base_dir {
        let raw_name: &str = if !ftex.relative_filename.is_empty() {
            &ftex.relative_filename
        } else {
            &ftex.filename
        };
        let normalized = raw_name.replace('\\', "/");
        if let Some(fname) = normalized.rsplit('/').next().filter(|s| !s.is_empty()) {
            for sub in ["", "textures", "Textures", "tex", "maps", "Maps"] {
                let p = if sub.is_empty() {
                    dir.join(fname)
                } else {
                    dir.join(sub).join(fname)
                };
                if p.is_file() {
                    if let Ok(b) = fs::read(p) {
                        return Some(b);
                    }
                }
            }
        }
    }

    None
}

fn tex_display_name(tex: &ufbx::Texture, fallback_idx: usize) -> String {
    let ftex = resolve_file_texture(tex);
    if !ftex.element.name.is_empty() {
        return ftex.element.name.to_string();
    }
    let candidate: &str = if !ftex.relative_filename.is_empty() {
        &ftex.relative_filename
    } else {
        &ftex.filename
    };
    let norm = candidate.replace('\\', "/");
    if let Some(fname) = norm.rsplit('/').next().filter(|s| !s.is_empty()) {
        return fname.to_string();
    }
    format!("FBX_Texture_{fallback_idx}")
}

fn make_slot_ref(tex: &ufbx::Texture, image_index: usize) -> TextureSlotRef {
    let ftex = resolve_file_texture(tex);
    let mut transform = UvTransform::default();
    if ftex.has_uv_transform {
        transform.offset = [
            ftex.uv_transform.translation.x as f32,
            ftex.uv_transform.translation.y as f32,
        ];
        transform.scale = [
            ftex.uv_transform.scale.x as f32,
            ftex.uv_transform.scale.y as f32,
        ];
    }
    TextureSlotRef {
        image_index,
        tex_coord: 0,
        wrap_s: convert_wrap(ftex.wrap_u),
        wrap_t: convert_wrap(ftex.wrap_v),
        transform,
    }
}

/// Packs separate FBX roughness and/or metalness maps into glTF's combined
/// metallic-roughness layout (G = roughness, B = metalness) so our PBR shader
/// renders both packed ORM maps and separate grayscale maps with 100% accuracy.
fn pack_fbx_metallic_roughness(
    rough_img: Option<&DecodedImage>,
    metal_img: Option<&DecodedImage>,
    roughness_is_glossiness: bool,
    base_metallic: f32,
    base_roughness: f32,
    name: String,
) -> DecodedImage {
    let (w, h) = match (rough_img, metal_img) {
        (Some(r), Some(m)) => (r.width.max(m.width), r.height.max(m.height)),
        (Some(r), None) => (r.width, r.height),
        (None, Some(m)) => (m.width, m.height),
        (None, None) => (1, 1),
    };
    let w = w.max(1);
    let h = h.max(1);

    let default_g = (base_roughness.clamp(0.0, 1.0) * 255.0).round() as u8;
    let default_b = (base_metallic.clamp(0.0, 1.0) * 255.0).round() as u8;

    let sample_ch = |img: &DecodedImage, x: u32, y: u32, ch: usize| -> u8 {
        let (iw, ih, ref data) = img.mips[0];
        let sx = ((x as u64 * iw as u64) / w as u64).min((iw - 1) as u64) as usize;
        let sy = ((y as u64 * ih as u64) / h as u64).min((ih - 1) as u64) as usize;
        data[(sy * iw as usize + sx) * 4 + ch]
    };

    let mut rgba = vec![255u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut g = match rough_img {
                Some(r) => sample_ch(r, x, y, 1), // G channel (equals R for grayscale)
                None => default_g,
            };
            if roughness_is_glossiness && rough_img.is_some() {
                g = 255 - g;
            }
            let b = match metal_img {
                Some(m) => sample_ch(m, x, y, 0), // R channel (equals B for grayscale)
                None => default_b,
            };
            let dst = ((y * w + x) * 4) as usize;
            rgba[dst] = 255;
            rgba[dst + 1] = g;
            rgba[dst + 2] = b;
            rgba[dst + 3] = 255;
        }
    }

    let mips = build_mip_chain(w, h, rgba);
    let (thumb_width, thumb_height, thumb_rgba) = mips
        .iter()
        .find(|(mw, mh, _)| (*mw).max(*mh) <= 256)
        .cloned()
        .unwrap_or_else(|| mips.last().unwrap().clone());

    DecodedImage {
        name,
        width: w,
        height: h,
        mips,
        thumb_width,
        thumb_height,
        thumb_rgba,
    }
}

pub fn load_fbx_model(path: &Path) -> Result<LoadedModel, String> {
    let t0 = Instant::now();
    let meta = fs::metadata(path).map_err(|e| format!("Cannot read file metadata: {e}"))?;
    let base_dir = path.parent();

    let opts = ufbx::LoadOpts {
        use_blender_pbr_material: true,
        generate_missing_normals: true,
        normalize_normals: true,
        normalize_tangents: true,
        ignore_animation: true,
        ignore_missing_external_files: true,
        target_axes: ufbx::CoordinateAxes {
            right: ufbx::CoordinateAxis::PositiveX,
            up: ufbx::CoordinateAxis::PositiveY,
            front: ufbx::CoordinateAxis::PositiveZ,
        },
        target_unit_meters: 1.0,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        ..Default::default()
    };

    let path_str = path
        .to_str()
        .ok_or_else(|| "FBX path contains invalid UTF-8".to_string())?;
    let scene =
        ufbx::load_file(path_str, opts).map_err(|e| format!("Failed to load FBX: {}", e.description))?;

    // Collect all unique textures referenced by materials so we decode them in parallel
    let mut tex_id_to_slot: HashMap<u32, usize> = HashMap::new();
    let mut raw_tex_jobs: Vec<(usize, String, Vec<u8>)> = Vec::new();

    let mut register_tex = |tex: &ufbx::Texture| -> Option<usize> {
        let ftex = resolve_file_texture(tex);
        let eid = ftex.element.element_id;
        if let Some(&idx) = tex_id_to_slot.get(&eid) {
            return Some(idx);
        }
        let bytes = load_texture_bytes(ftex, base_dir)?;
        let idx = raw_tex_jobs.len();
        let name = tex_display_name(ftex, idx);
        tex_id_to_slot.insert(eid, idx);
        raw_tex_jobs.push((idx, name, bytes));
        Some(idx)
    };

    for mat in &scene.materials {
        let maps = [
            &mat.pbr.base_color,
            &mat.fbx.diffuse_color,
            &mat.pbr.metalness,
            &mat.pbr.roughness,
            &mat.pbr.normal_map,
            &mat.fbx.normal_map,
            &mat.fbx.bump,
            &mat.pbr.emission_color,
            &mat.fbx.emission_color,
            &mat.pbr.coat_factor,
            &mat.pbr.opacity,
            &mat.fbx.transparency_color,
        ];
        for m in maps {
            if let Some(t) = &m.texture {
                let _ = register_tex(t);
            }
        }
        for mt in &mat.textures {
            let _ = register_tex(&mt.texture);
        }
    }

    // Parallel decode + mipmap generation across CPU cores
    let mut images: Vec<DecodedImage> = if raw_tex_jobs.len() <= 1 {
        raw_tex_jobs
            .into_iter()
            .map(|(idx, name, bytes)| decode_raw_image_bytes(&bytes, idx, Some(name)))
            .collect()
    } else {
        let mut results: Vec<Option<DecodedImage>> = vec![None; raw_tex_jobs.len()];
        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(raw_tex_jobs.len());
            for (idx, name, bytes) in &raw_tex_jobs {
                let idx = *idx;
                let name = name.clone();
                let sl = bytes.as_slice();
                handles.push(s.spawn(move || (idx, decode_raw_image_bytes(sl, idx, Some(name)))));
            }
            for h in handles {
                if let Ok((idx, dec)) = h.join() {
                    results[idx] = Some(dec);
                }
            }
        });
        results
            .into_iter()
            .enumerate()
            .map(|(i, o)| o.unwrap_or_else(|| decode_raw_image_bytes(&[], i, None)))
            .collect()
    };

    // Convert FBX materials (PBR or classic Phong/Lambert) to LoadedMaterial
    let mut materials = Vec::with_capacity(scene.materials.len() + 1);
    let mut mat_id_to_idx: HashMap<u32, usize> = HashMap::new();
    let mut texture_catalog = Vec::new();
    let mut seen_catalog: HashMap<(usize, String), ()> = HashMap::new();
    let mut features_used: Vec<String> = Vec::new();
    let mut add_feature = |name: &str| {
        if !features_used.iter().any(|s| s == name) {
            features_used.push(name.to_string());
        }
    };

    for (mi, mat) in scene.materials.iter().enumerate() {
        mat_id_to_idx.insert(mat.element.element_id, mi);
        let name = if mat.element.name.is_empty() {
            format!("Material {}", mi + 1)
        } else {
            mat.element.name.to_string()
        };

        let is_pbr = mat.features.pbr.enabled;
        if is_pbr {
            add_feature("FBX PBR");
        } else {
            add_feature("FBX Lambert/Phong");
        }

        // Resolve texture helper: pick first available texture across candidate maps
        let pick_tex = |candidates: &[&ufbx::MaterialMap]| -> Option<TextureSlotRef> {
            for m in candidates {
                if let Some(t) = &m.texture {
                    let eid = resolve_file_texture(t).element.element_id;
                    if let Some(&idx) = tex_id_to_slot.get(&eid) {
                        return Some(make_slot_ref(t, idx));
                    }
                }
            }
            None
        };

        // Base color texture + factor
        let base_color_tex = pick_tex(&[&mat.pbr.base_color, &mat.fbx.diffuse_color]);

        let base_map = if mat.pbr.base_color.has_value {
            &mat.pbr.base_color
        } else {
            &mat.fbx.diffuse_color
        };

        let mut base_color = if base_color_tex.is_some() {
            // In FBX, the scalar DiffuseColor/BaseColor is a fallback when a texture is bound;
            // keep factor white so embedded textures render at their true full brightness.
            [1.0, 1.0, 1.0, 1.0]
        } else if base_map.has_value {
            let v = base_map.value_vec4;
            if is_pbr {
                // Blender/glTF/Physical PBR materials in ufbx store linear RGB directly
                [
                    (v.x as f32).clamp(0.0, 1.0),
                    (v.y as f32).clamp(0.0, 1.0),
                    (v.z as f32).clamp(0.0, 1.0),
                    1.0,
                ]
            } else {
                let df = if mat.fbx.diffuse_factor.has_value {
                    (mat.fbx.diffuse_factor.value_vec4.x as f32).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                [
                    srgb_to_linear(v.x as f32 * df),
                    srgb_to_linear(v.y as f32 * df),
                    srgb_to_linear(v.z as f32 * df),
                    1.0,
                ]
            }
        } else {
            [0.75, 0.75, 0.75, 1.0]
        };

        // Metallic & Roughness
        let mut metallic = if mat.pbr.metalness.has_value {
            mat.pbr.metalness.value_vec4.x as f32
        } else {
            0.0
        };
        let mut roughness = if mat.pbr.roughness.has_value {
            let r = mat.pbr.roughness.value_vec4.x as f32;
            if mat.features.roughness_as_glossiness.enabled {
                1.0 - r
            } else {
                r
            }
        } else if mat.fbx.specular_exponent.has_value {
            // Convert classic Phong shininess exponent to GGX roughness
            let shininess = (mat.fbx.specular_exponent.value_vec4.x as f32).max(1.0);
            (2.0 / (shininess + 2.0)).sqrt().clamp(0.08, 0.95)
        } else {
            0.65
        };

        let rough_slot = mat.pbr.roughness.texture.as_ref().and_then(|t| {
            let eid = resolve_file_texture(t).element.element_id;
            tex_id_to_slot.get(&eid).map(|&idx| (t, idx))
        });
        let metal_slot = mat.pbr.metalness.texture.as_ref().and_then(|t| {
            let eid = resolve_file_texture(t).element.element_id;
            tex_id_to_slot.get(&eid).map(|&idx| (t, idx))
        });

        let metallic_roughness_tex = match (rough_slot, metal_slot) {
            (Some((rt, ri)), Some((_, mi_idx))) if ri == mi_idx => {
                // Already a shared packed metallic-roughness texture!
                metallic = 1.0;
                roughness = 1.0;
                Some(make_slot_ref(rt, ri))
            }
            (Some((rt, ri)), Some((_, mi_idx))) => {
                let packed = pack_fbx_metallic_roughness(
                    images.get(ri),
                    images.get(mi_idx),
                    mat.features.roughness_as_glossiness.enabled,
                    metallic,
                    roughness,
                    format!("{name}_MR_Packed"),
                );
                let new_idx = images.len();
                images.push(packed);
                metallic = 1.0;
                roughness = 1.0;
                Some(make_slot_ref(rt, new_idx))
            }
            (Some((rt, ri)), None) => {
                let packed = pack_fbx_metallic_roughness(
                    images.get(ri),
                    None,
                    mat.features.roughness_as_glossiness.enabled,
                    metallic,
                    roughness,
                    format!("{name}_Roughness"),
                );
                let new_idx = images.len();
                images.push(packed);
                metallic = 1.0;
                roughness = 1.0;
                Some(make_slot_ref(rt, new_idx))
            }
            (None, Some((mt, mi_idx))) => {
                let packed = pack_fbx_metallic_roughness(
                    None,
                    images.get(mi_idx),
                    false,
                    metallic,
                    roughness,
                    format!("{name}_Metalness"),
                );
                let new_idx = images.len();
                images.push(packed);
                metallic = 1.0;
                roughness = 1.0;
                Some(make_slot_ref(mt, new_idx))
            }
            (None, None) => None,
        };

        // Normal map
        let normal_tex = pick_tex(&[&mat.pbr.normal_map, &mat.fbx.normal_map, &mat.fbx.bump]);

        // Emissive
        let em_map = if mat.pbr.emission_color.has_value {
            &mat.pbr.emission_color
        } else {
            &mat.fbx.emission_color
        };
        let em_fac = if mat.pbr.emission_factor.has_value {
            mat.pbr.emission_factor.value_vec4.x as f32
        } else if mat.fbx.emission_factor.has_value {
            mat.fbx.emission_factor.value_vec4.x as f32
        } else {
            0.0
        };
        let emissive_tex = pick_tex(&[&mat.pbr.emission_color, &mat.fbx.emission_color]);
        let emissive_factor = if emissive_tex.is_some() {
            let s = if em_fac > 0.001 { em_fac } else { 1.0 };
            [s, s, s]
        } else if em_map.has_value && em_fac > 0.001 {
            let v = em_map.value_vec4;
            [
                srgb_to_linear(v.x as f32) * em_fac,
                srgb_to_linear(v.y as f32) * em_fac,
                srgb_to_linear(v.z as f32) * em_fac,
            ]
        } else {
            [0.0, 0.0, 0.0]
        };

        // Clearcoat
        let clearcoat_factor = if mat.features.coat.enabled && mat.pbr.coat_factor.has_value {
            add_feature("Clearcoat");
            mat.pbr.coat_factor.value_vec4.x as f32
        } else {
            0.0
        };
        let clearcoat_roughness = if mat.pbr.coat_roughness.has_value {
            let r = mat.pbr.coat_roughness.value_vec4.x as f32;
            if mat.features.coat_roughness_as_glossiness.enabled {
                1.0 - r
            } else {
                r
            }
        } else {
            0.1
        };
        let clearcoat_tex = if mat.pbr.coat_factor.texture_enabled {
            mat.pbr.coat_factor.texture.as_ref().and_then(|t| {
                let eid = resolve_file_texture(t).element.element_id;
                tex_id_to_slot.get(&eid).map(|&idx| make_slot_ref(t, idx))
            })
        } else {
            None
        };

        // Transmission & Opacity
        let transmission_factor =
            if mat.features.transmission.enabled && mat.pbr.transmission_factor.has_value {
                add_feature("Transmission");
                mat.pbr.transmission_factor.value_vec4.x as f32
            } else {
                0.0
            };
        let ior = if mat.pbr.specular_ior.has_value {
            (mat.pbr.specular_ior.value_vec4.x as f32).clamp(1.0, 3.0)
        } else {
            1.5
        };

        let opacity = if mat.features.opacity.enabled && mat.pbr.opacity.has_value {
            mat.pbr.opacity.value_vec4.x as f32
        } else if mat.fbx.transparency_factor.has_value {
            let tf = mat.fbx.transparency_factor.value_vec4.x as f32;
            let tc = if mat.fbx.transparency_color.has_value {
                let v = mat.fbx.transparency_color.value_vec4;
                ((v.x + v.y + v.z) / 3.0) as f32
            } else {
                1.0
            };
            (1.0 - tf * tc).clamp(0.0, 1.0)
        } else {
            1.0
        };
        base_color[3] = opacity;

        let alpha_mode = if opacity < 0.99 {
            MaterialAlphaMode::Blend
        } else {
            MaterialAlphaMode::Opaque
        };

        // Catalog textures for Inspector gallery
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
        add_cat(&emissive_tex, "Emissive", true);
        add_cat(&clearcoat_tex, "Clearcoat", false);

        materials.push(LoadedMaterial {
            name,
            base_color_factor: base_color,
            metallic_factor: metallic.clamp(0.0, 1.0),
            roughness_factor: roughness.clamp(0.04, 1.0),
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            emissive_factor,
            emissive_strength: 1.0,
            clearcoat_factor,
            clearcoat_roughness,
            transmission_factor,
            ior,
            alpha_mode,
            alpha_cutoff: 0.5,
            double_sided: mat.features.double_sided.enabled,
            unlit: mat.features.unlit.enabled,
            base_color_tex,
            metallic_roughness_tex,
            normal_tex,
            occlusion_tex: None,
            emissive_tex,
            clearcoat_tex,
            clearcoat_roughness_tex: None,
            transmission_tex: None,
        });
    }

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
    fn visit_fbx_node(
        node: &ufbx::Node,
        depth: usize,
        mat_id_to_idx: &HashMap<u32, usize>,
        default_mat_idx: usize,
        primitives: &mut Vec<LoadedPrimitive>,
        nodes: &mut Vec<SceneNodeInfo>,
        total_tris: &mut usize,
        total_verts: &mut usize,
        mesh_count: &mut usize,
        global_min: &mut Vec3,
        global_max: &mut Vec3,
    ) -> usize {
        let my_id = nodes.len();
        let name = if node.element.name.is_empty() {
            if node.mesh.is_some() {
                format!("Mesh_{my_id}")
            } else {
                format!("Node_{my_id}")
            }
        } else {
            node.element.name.to_string()
        };

        nodes.push(SceneNodeInfo {
            id: my_id,
            name,
            depth,
            visible: true,
            is_mesh: node.mesh.is_some(),
            triangles: 0,
            bounds_min: Vec3::splat(f32::INFINITY),
            bounds_max: Vec3::splat(f32::NEG_INFINITY),
            has_bounds: false,
            children: Vec::new(),
        });

        let mut node_tris = 0usize;
        let mut node_min = Vec3::splat(f32::INFINITY);
        let mut node_max = Vec3::splat(f32::NEG_INFINITY);

        if let Some(mesh) = &node.mesh {
            *mesh_count += 1;
            let world = mat4_from_ufbx(&node.geometry_to_world);
            let det = world.determinant();
            let flip_winding = det < 0.0;
            let linear_mat = Mat3::from_mat4(world);
            let normal_mat = if det.abs() > 1e-12 {
                linear_mat.inverse().transpose()
            } else {
                Mat3::IDENTITY
            };

            let max_tri_indices = (mesh.max_face_triangles.max(1)) * 3;
            let mut tri_buf = vec![0u32; max_tri_indices];

            let has_uv0 = mesh.vertex_uv.exists;
            let uv1_set = mesh.uv_sets.get(1).filter(|s| s.vertex_uv.exists);
            let has_tangent = mesh.vertex_tangent.exists;
            let has_bitangent = mesh.vertex_bitangent.exists;
            let has_color = mesh.vertex_color.exists;

            // Build a unified iterator of (material_index, face_indices_slice)
            let parts: Vec<(usize, Vec<u32>)> = if !mesh.material_parts.is_empty() {
                mesh.material_parts
                    .iter()
                    .filter(|p| p.num_triangles > 0)
                    .map(|p| {
                        let mat_idx = mesh
                            .materials
                            .get(p.index as usize)
                            .and_then(|m| mat_id_to_idx.get(&m.element.element_id).copied())
                            .unwrap_or(default_mat_idx);
                        (mat_idx, p.face_indices.to_vec())
                    })
                    .collect()
            } else {
                let mat_idx = mesh
                    .materials
                    .first()
                    .and_then(|m| mat_id_to_idx.get(&m.element.element_id).copied())
                    .unwrap_or(default_mat_idx);
                vec![(mat_idx, (0..mesh.faces.len() as u32).collect())]
            };

            for (material_index, face_indices) in parts {
                let mut vertices = Vec::with_capacity(face_indices.len() * 3);
                let mut indices = Vec::with_capacity(face_indices.len() * 3);
                let mut prim_min = Vec3::splat(f32::INFINITY);
                let mut prim_max = Vec3::splat(f32::NEG_INFINITY);

                for &fi in &face_indices {
                    let face = mesh.faces[fi as usize];
                    let num_tris = ufbx::triangulate_face(&mut tri_buf, mesh, face) as usize;
                    for t_idx in 0..num_tris {
                        let mut corner_ids = [
                            tri_buf[t_idx * 3] as usize,
                            tri_buf[t_idx * 3 + 1] as usize,
                            tri_buf[t_idx * 3 + 2] as usize,
                        ];
                        if flip_winding {
                            corner_ids.swap(1, 2);
                        }
                        for corner in corner_ids {
                            let vp = mesh.vertex_position[corner];
                            let p = world.transform_point3(Vec3::new(
                                vp.x as f32,
                                vp.y as f32,
                                vp.z as f32,
                            ));
                            prim_min = prim_min.min(p);
                            prim_max = prim_max.max(p);

                            let n = if mesh.vertex_normal.exists {
                                let vn = mesh.vertex_normal[corner];
                                (normal_mat * Vec3::new(vn.x as f32, vn.y as f32, vn.z as f32))
                                    .normalize_or_zero()
                            } else {
                                Vec3::Y
                            };

                            let tangent = if has_tangent {
                                let vt = mesh.vertex_tangent[corner];
                                let tv = (linear_mat
                                    * Vec3::new(vt.x as f32, vt.y as f32, vt.z as f32))
                                .normalize_or_zero();
                                let sign = if has_bitangent {
                                    let vb = mesh.vertex_bitangent[corner];
                                    let bv = (linear_mat
                                        * Vec3::new(vb.x as f32, vb.y as f32, vb.z as f32))
                                    .normalize_or_zero();
                                    let s = if n.cross(tv).dot(bv) < 0.0 { -1.0 } else { 1.0 };
                                    if flip_winding { -s } else { s }
                                } else if flip_winding {
                                    -1.0
                                } else {
                                    1.0
                                };
                                [tv.x, tv.y, tv.z, sign]
                            } else {
                                [0.0, 0.0, 0.0, 1.0]
                            };

                            // Flip V coordinate from FBX bottom-left origin to wgpu/glTF top-left
                            let uv0 = if has_uv0 {
                                let u = mesh.vertex_uv[corner];
                                [u.x as f32, 1.0 - u.y as f32]
                            } else {
                                [0.0, 0.0]
                            };
                            let uv1 = if let Some(s1) = uv1_set {
                                let u = s1.vertex_uv[corner];
                                [u.x as f32, 1.0 - u.y as f32]
                            } else {
                                uv0
                            };

                            let color = if has_color {
                                let c = mesh.vertex_color[corner];
                                [c.x as f32, c.y as f32, c.z as f32, c.w as f32]
                            } else {
                                [1.0, 1.0, 1.0, 1.0]
                            };

                            let out_idx = vertices.len() as u32;
                            vertices.push(Vertex {
                                position: p.to_array(),
                                normal: n.to_array(),
                                tangent,
                                uv0,
                                uv1,
                                color,
                            });
                            indices.push(out_idx);
                        }
                    }
                }

                if indices.len() >= 3 {
                    let tris = indices.len() / 3;
                    node_tris += tris;
                    *total_tris += tris;
                    *total_verts += vertices.len();
                    node_min = node_min.min(prim_min);
                    node_max = node_max.max(prim_max);
                    *global_min = global_min.min(prim_min);
                    *global_max = global_max.max(prim_max);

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
        }

        let mut child_ids = Vec::new();
        for child in &node.children {
            let cid = visit_fbx_node(
                child,
                depth + 1,
                mat_id_to_idx,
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

    for child in &scene.root_node.children {
        visit_fbx_node(
            child,
            0,
            &mat_id_to_idx,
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
        .unwrap_or_else(|| "model.fbx".to_string());

    let maj = scene.metadata.version / 1000;
    let min = (scene.metadata.version % 1000) / 100;
    let kind = if scene.metadata.ascii { "ASCII" } else { "Binary" };
    let format_label = if scene.metadata.version > 0 {
        format!("FBX {maj}.{min} ({kind})")
    } else {
        format!("FBX ({kind})")
    };

    let generator = if !scene.metadata.creator.is_empty() {
        Some(scene.metadata.creator.to_string())
    } else if !scene.metadata.original_application.name.is_empty() {
        Some(format!(
            "{} {}",
            scene.metadata.original_application.name,
            scene.metadata.original_application.version
        ))
    } else {
        None
    };

    let stats = ModelStats {
        file_name,
        file_path: path.to_path_buf(),
        file_size_bytes: meta.len(),
        format_label,
        generator,
        extensions_used: features_used,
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
