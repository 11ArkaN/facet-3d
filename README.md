<div align="center">

<img src="assets/icons/128x128.png" alt="Facet 3D Icon" width="96" height="96" />

# Facet 3D

**Fast, native Rust desktop 3D viewer for `.glb`, `.gltf`, and `.fbx` models.**  
Built with `wgpu` (Vulkan / DirectX 12), `winit`, `egui`, `gltf`, and `ufbx` - zero JavaScript, zero Electron, single ~11.7 MB standalone binary.

[![Release](https://img.shields.io/github/v/release/11ArkaN/facet-3d?style=flat-square&color=f59e0b)](https://github.com/11ArkaN/facet-3d/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-1f2228?style=flat-square)](#download)
[![Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20wgpu-e86026?style=flat-square)](#architecture)
[![CI](https://img.shields.io/github/actions/workflow/status/11ArkaN/facet-3d/ci.yml?style=flat-square&label=build)](https://github.com/11ArkaN/facet-3d/actions)
[![License: MIT](https://img.shields.io/badge/license-MIT-34d399?style=flat-square)](LICENSE)

[**Download Latest Release**](https://github.com/11ArkaN/facet-3d/releases/latest) · [**Features**](#features) · [**Controls**](#controls) · [**Build from Source**](#build-from-source)

</div>

---

<div align="center">
  <img src="docs/preview.png" alt="Facet 3D PBR Render Showcase" width="100%" />
</div>

---

## Download

Grab the prebuilt standalone Windows x64 executable from the [**Latest Release**](https://github.com/11ArkaN/facet-3d/releases/latest):

1. Download **`Facet-v1.1.0-windows-x64.zip`** (or standalone **`facet.exe`**).
2. Extract it anywhere (for example `C:\Tools\Facet\`).
3. Register `.glb`, `.gltf`, and `.fbx` in Windows Explorer (no administrator rights required):
   - Open `facet.exe` and click **Register Explorer** in the top bar, or
   - Run `.\facet.exe --register` (or `.\register-explorer.ps1`).
4. Double-click any `.glb`, `.gltf`, or `.fbx` file in Windows Explorer to preview it immediately.

> To remove the Windows Explorer file association at any time, click **Unregister** inside the Info tab or run `.\facet.exe --unregister`.

---

## Features

### Native Speed & Zero Bloat
- **Pure Rust binary (~11 MB)**: No Electron, no Node.js, no WebView2 runtime.
- **Vulkan-first GPU pipeline** with automatic DirectX 12 fallback for sub-second startup and crisp 4x MSAA rendering.
- **Parallel asset loading**: Concurrent background `.glb` parsing, multi-threaded PNG/JPEG/WebP texture decoding, and precomputed mipmap pyramids.
- **Flicker-free dark launch**: First frame renders before the window becomes visible, paired with a custom frameless titlebar with native-style 8-edge resize and window controls.

### Full glTF 2.0 & FBX PBR Support
- **glTF 2.0 & GLB**: Base Color (sRGB), Normal maps (vertex tangents + automatic screen-space cotangent fallback), Metallic-Roughness, Ambient Occlusion, Emissive, `KHR_materials_clearcoat`, `KHR_materials_transmission`, `KHR_materials_ior`, `KHR_materials_emissive_strength`, `KHR_materials_unlit`, `KHR_texture_transform`, multi-UV (`TEXCOORD_0` / `TEXCOORD_1`), alpha modes, double-sided, and vertex colors.
- **Autodesk FBX (Binary & ASCII)**: Powered by `ufbx` with automatic right-handed Y-up meter conversion, N-gon triangulation, multi-material mesh parts, embedded media & smart external texture discovery, Blender/Maya/3ds Max PBR + classic Lambert/Phong material mapping, and automatic metallic/roughness texture packing.
- **Mipmaps & 16x Anisotropic Filtering**: Sharp texture detail at oblique viewing angles.

### Lighting, Shading & Inspection
- **2048x2048 PCF Directional Shadows** + soft radial ground contact shadow.
- **5 Studio Lighting Presets**: *Studio Softbox*, *Daylight*, *Warehouse*, *Dark Rim*, and *Neutral*, with live light angle rotation (`Shift + Left Drag`), exposure, and IBL strength sliders.
- **Tone Mapping**: Switch between **AgX**, **ACES Filmic**, and **Khronos PBR Neutral**.
- **Shading Modes**: `PBR`, `Clay`, `Normals`, `UV Checker`, plus on-demand `Wireframe` overlay (`W`), metric ground grid (`G`), and bounding box / real-world dimensions in meters.
- **Inspector & Texture Gallery**:
  - **Info**: Real-world dimensions (`W x H x D`), triangle/vertex/mesh stats, glTF version, generator, active extensions, and Explorer integration controls.
  - **Scene Outliner**: Searchable hierarchy with per-node visibility toggles and click-to-focus framing.
  - **Materials**: Swatches, metallic/roughness values, clearcoat/transmission/emissive readouts, and active map badges.
  - **Textures**: Live thumbnail gallery of every embedded texture with click-to-zoom lightbox preview.
- **PNG Export**: One-click clean viewport screenshot export (`P`) or headless CLI render (`facet.exe --screenshot out.png model.glb`).

### Windows Explorer Integration
- Registers `.glb`, `.gltf`, and `.fbx` in `HKCU\Software\Classes` and `RegisteredApplications` (per-user, no UAC prompt) with embedded custom icon and instant `SHChangeNotify` Explorer refresh.
- **Single-Instance IPC (Win32 Named Pipe)**: Double-clicking another `.glb`, `.gltf`, or `.fbx` while Facet is already open instantly switches models in the existing window and brings it to focus.
- **Folder Browser**: Automatically discovers all sibling `.glb`, `.gltf`, and `.fbx` files in the same folder so you can flip through entire asset directories with `Left` / `Right` arrow keys.

---

## Controls

| Input | Action |
|---|---|
| `Left Drag` | Orbit camera |
| `Right / Middle Drag` | Pan camera |
| `Shift + Left Drag` | Rotate studio lighting angle |
| `Scroll` | Zoom in / out |
| `Left` / `Right` | Previous / next model in folder |
| `F` or `R` | Fit / reset camera |
| `1` / `2` / `3` / `4` | Iso / Front / Side / Top camera preset |
| `G` | Toggle metric ground grid |
| `W` | Toggle wireframe overlay |
| `Space` | Toggle auto-rotate turntable |
| `I` | Toggle Inspector drawer |
| `B` | Toggle Folder browser drawer |
| `H` | Toggle viewport telemetry HUD |
| `P` | Save PNG screenshot |
| `Ctrl + O` | Open `.glb` / `.gltf` file |
| `Esc` | Clear focus / close texture lightbox |

---

## CLI Usage

```powershell
# Open a model
facet.exe path\to\model.glb

# Register .glb and .gltf associations in Windows Explorer (per-user)
facet.exe --register

# Remove Windows Explorer associations
facet.exe --unregister

# Headless GPU render to PNG (1280x800, 4x MSAA)
facet.exe --screenshot preview.png path\to\model.glb
```

---

## Build from Source

### Prerequisites
- [Rust](https://rustup.rs/) (1.80+ recommended)
- Windows 10 / 11 with MSVC Build Tools (Visual Studio Build Tools)

### Build

```powershell
git clone https://github.com/11ArkaN/facet-3d.git
cd facet-3d
cargo build --release
```

The standalone executable will be generated at `target\release\facet.exe`.

---

## Architecture

- [`src/main.rs`](src/main.rs) - Event loop, CLI flags, Vulkan-first GPU init, concurrent background model preloading, custom frameless window handling.
- [`src/model.rs`](src/model.rs) - Unified 3D model dispatcher, glTF 2.0 / GLB parser, scene graph transforms, parallel image decoding & mipmap pyramid builder.
- [`src/fbx_loader.rs`](src/fbx_loader.rs) - Autodesk FBX (Binary & ASCII) loader powered by `ufbx` with PBR/Lambert/Phong mapping, embedded & external texture resolution, and automatic metallic-roughness packing.
- [`src/renderer.rs`](src/renderer.rs) - `wgpu` rendering pipeline (shadow depth pass, 4x MSAA opaque & sorted transparent passes, ground shadow receiver, lazy wireframes, headless PNG capture).
- [`src/shaders/pbr.wgsl`](src/shaders/pbr.wgsl) - Cook-Torrance GGX PBR shader with analytical HDR studio IBL, clearcoat, transmission, emissive strength, PCF shadows, and AgX/ACES/Neutral tone mapping.
- [`src/ui.rs`](src/ui.rs) - Native GPU `egui` workstation UI, custom titlebar, folder drawer, outliner, material & texture gallery.
- [`src/file_assoc.rs`](src/file_assoc.rs) - Windows `HKCU` Registry `.glb` / `.gltf` file association manager + `SHChangeNotify`.
- [`src/single_instance.rs`](src/single_instance.rs) - Win32 Named Pipe IPC for instant single-instance switching from Explorer.

---

## License

MIT License - see [LICENSE](LICENSE) for details.
