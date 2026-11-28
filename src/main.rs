#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod camera;
mod fbx_loader;
mod file_assoc;
mod model;
mod renderer;
mod single_instance;
mod ui;

use camera::{CameraPreset, OrbitCamera};
use file_assoc::FileAssocStatus;
use model::{is_model_path, list_sibling_models, load_model, LoadedModel, SiblingModel};
use renderer::{SceneRenderer, ViewerSettings};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::Instant;
use ui::{apply_facet_theme, draw_ui, UiState};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{CursorIcon, Icon, ResizeDirection, Window, WindowId};

struct AsyncLoadOutput {
    generation: u64,
    canonical_path: PathBuf,
    result: Result<LoadedModel, String>,
    siblings: Vec<SiblingModel>,
}

enum UserEvent {
    ExternalOpen(Option<PathBuf>),
    ModelLoaded(Box<AsyncLoadOutput>),
}

fn load_window_icon() -> Option<Icon> {
    let png_bytes = include_bytes!("../assets/icons/32x32.png");
    let img = image::load_from_memory(png_bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

fn extract_cli_model(args: &[String]) -> Option<PathBuf> {
    let mut skip_next = false;
    for arg in args.iter().skip(1) {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--screenshot" {
            skip_next = true;
            continue;
        }
        if arg.starts_with('-') {
            continue;
        }
        let cleaned = arg.trim_matches('"');
        let p = PathBuf::from(cleaned);
        if p.exists() && p.is_file() && is_model_path(&p) {
            return Some(p);
        }
    }
    None
}

/// Initializes wgpu prioritizing Vulkan first (instant ~75ms startup + ~50ms SPIR-V shaders on Windows),
/// with automatic fallback to DX12/Primary on machines without a Vulkan ICD.
fn create_fast_surface_gpu(
    window: Arc<Window>,
) -> (
    wgpu::Surface<'static>,
    wgpu::Adapter,
    wgpu::Device,
    wgpu::Queue,
) {
    let backend_order = [
        wgpu::Backends::VULKAN,
        wgpu::Backends::DX12,
        wgpu::Backends::PRIMARY,
    ];

    for backends in backend_order {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let Ok(surface) = instance.create_surface(window.clone()) else {
            continue;
        };
        let Some(adapter) = pollster::block_on(instance.request_adapter(
            &wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            },
        )) else {
            continue;
        };
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("FacetDevice"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        )) else {
            continue;
        };
        return (surface, adapter, device, queue);
    }

    panic!("Failed initializing any compatible GPU adapter (Vulkan/DX12)");
}

fn create_fast_headless_gpu() -> Result<(wgpu::Device, wgpu::Queue), String> {
    for backends in [
        wgpu::Backends::VULKAN,
        wgpu::Backends::DX12,
        wgpu::Backends::PRIMARY,
    ] {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let Some(adapter) = pollster::block_on(instance.request_adapter(
            &wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            },
        )) else {
            continue;
        };
        if let Ok(pair) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("FacetHeadlessDevice"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        )) {
            return Ok(pair);
        }
    }
    Err("No GPU adapter found for headless rendering".to_string())
}

fn run_headless_screenshot(model_path: &Path, out_png: &Path) -> Result<(), String> {
    // Load 3D model concurrently with GPU initialization!
    let path_owned = model_path.to_path_buf();
    let loader_handle = std::thread::spawn(move || load_model(&path_owned));

    let (device, queue) = create_fast_headless_gpu()?;
    let width = 1280u32;
    let height = 800u32;
    let mut renderer = SceneRenderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        width,
        height,
    );

    let loaded = loader_handle
        .join()
        .map_err(|_| "Model loader thread panicked".to_string())??;
    renderer.upload_model(&device, &queue, &loaded);

    let mut cam = OrbitCamera::new();
    cam.frame_bounds(loaded.center, loaded.radius, CameraPreset::Iso, true);
    let settings = ViewerSettings::default();
    let vis = vec![true; loaded.nodes.len()];

    let (w, h, rgba) = renderer.capture_png_rgba(&device, &queue, &cam, &settings, &vis)?;
    image::save_buffer(out_png, &rgba, w, h, image::ColorType::Rgba8)
        .map_err(|e| format!("Failed writing PNG: {e}"))?;
    Ok(())
}

struct GpuState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: SceneRenderer,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
}

struct FacetApp {
    preload_rx: Option<mpsc::Receiver<AsyncLoadOutput>>,
    proxy: EventLoopProxy<UserEvent>,
    gpu: Option<GpuState>,

    camera: OrbitCamera,
    settings: ViewerSettings,
    ui_state: UiState,
    assoc_status: FileAssocStatus,

    model: Option<LoadedModel>,
    node_visibility: Vec<bool>,
    siblings: Vec<SiblingModel>,
    active_sibling_idx: Option<usize>,
    load_error: Option<String>,
    load_generation: u64,

    // Input tracking
    left_dragging: bool,
    right_dragging: bool,
    middle_dragging: bool,
    last_cursor: Option<(f64, f64)>,
    modifiers: ModifiersState,

    last_frame: Instant,
    fps_accum: f32,
    fps_frames: u32,
    fps_display: f32,
}

impl FacetApp {
    fn new(
        preload_rx: Option<mpsc::Receiver<AsyncLoadOutput>>,
        initial_gen: u64,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Self {
        Self {
            preload_rx,
            proxy,
            gpu: None,
            camera: OrbitCamera::new(),
            settings: ViewerSettings::default(),
            ui_state: UiState::new(),
            assoc_status: file_assoc::get_status(),
            model: None,
            node_visibility: Vec::new(),
            siblings: Vec::new(),
            active_sibling_idx: None,
            load_error: None,
            load_generation: initial_gen,
            left_dragging: false,
            right_dragging: false,
            middle_dragging: false,
            last_cursor: None,
            modifiers: ModifiersState::empty(),
            last_frame: Instant::now(),
            fps_accum: 0.0,
            fps_frames: 0,
            fps_display: 60.0,
        }
    }

    fn request_load_model_async(&mut self, path: PathBuf) {
        self.load_generation += 1;
        let gen = self.load_generation;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let canonical = std::fs::canonicalize(&path).unwrap_or(path);
            let result = load_model(&canonical);
            let siblings = list_sibling_models(&canonical);
            let _ = proxy.send_event(UserEvent::ModelLoaded(Box::new(AsyncLoadOutput {
                generation: gen,
                canonical_path: canonical,
                result,
                siblings,
            })));
        });
    }

    fn apply_loaded_output(&mut self, out: AsyncLoadOutput) {
        if out.generation < self.load_generation {
            return;
        }
        match out.result {
            Ok(loaded) => {
                self.load_error = None;
                self.node_visibility = vec![true; loaded.nodes.len()];
                self.camera
                    .frame_bounds(loaded.center, loaded.radius, CameraPreset::Iso, true);

                if let Some(gpu) = &mut self.gpu {
                    gpu.renderer.upload_model(&gpu.device, &gpu.queue, &loaded);
                    if self.settings.wireframe_overlay {
                        gpu.renderer.ensure_wireframes(&gpu.device, &loaded);
                    }
                    self.ui_state.rebuild_thumbnails(&gpu.egui_ctx, &loaded);
                    gpu.window
                        .set_title(&format!("{} - Facet 3D", loaded.stats.file_name));
                }

                self.siblings = out.siblings;
                self.active_sibling_idx = self.siblings.iter().position(|s| {
                    std::fs::canonicalize(&s.path).unwrap_or_else(|_| s.path.clone())
                        == out.canonical_path
                });

                self.model = Some(loaded);
            }
            Err(e) => {
                self.load_error = Some(e.clone());
                self.ui_state.set_toast(e, true);
            }
        }
    }

    fn step_sibling(&mut self, delta: isize) {
        if self.siblings.is_empty() {
            return;
        }
        let len = self.siblings.len() as isize;
        let cur = self.active_sibling_idx.unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(len) as usize;
        let path = self.siblings[next].path.clone();
        self.request_load_model_async(path);
    }

    fn open_file_dialog(&mut self) {
        let mut dlg = rfd::FileDialog::new()
            .set_title("Open 3D Model")
            .add_filter("3D Models (GLB, glTF, FBX)", &["glb", "gltf", "fbx"])
            .add_filter("glTF / GLB", &["glb", "gltf"])
            .add_filter("Autodesk FBX", &["fbx"]);
        if let Some(m) = &self.model {
            if let Some(parent) = m.stats.file_path.parent() {
                dlg = dlg.set_directory(parent);
            }
        }
        if let Some(path) = dlg.pick_file() {
            self.request_load_model_async(path);
        }
    }

    fn save_screenshot_dialog(&mut self) {
        let default_name = self
            .model
            .as_ref()
            .map(|m| {
                let stem = m
                    .stats
                    .file_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "render".to_string());
                format!("{stem}_preview.png")
            })
            .unwrap_or_else(|| "facet_preview.png".to_string());

        let Some(out_path) = rfd::FileDialog::new()
            .set_title("Export Viewport Screenshot")
            .set_file_name(&default_name)
            .add_filter("PNG Image", &["png"])
            .save_file()
        else {
            return;
        };

        let Some(gpu) = &mut self.gpu else { return };
        match gpu.renderer.capture_png_rgba(
            &gpu.device,
            &gpu.queue,
            &self.camera,
            &self.settings,
            &self.node_visibility,
        ) {
            Ok((w, h, rgba)) => {
                if let Err(e) = image::save_buffer(&out_path, &rgba, w, h, image::ColorType::Rgba8)
                {
                    self.ui_state.set_toast(format!("Save failed: {e}"), true);
                } else {
                    self.ui_state.set_toast(format!("Saved PNG ({w}x{h})"), false);
                }
            }
            Err(e) => self.ui_state.set_toast(format!("Capture failed: {e}"), true),
        }
    }

    fn reveal_active_in_explorer(&mut self) {
        #[cfg(windows)]
        if let Some(m) = &self.model {
            let p = m.stats.file_path.to_string_lossy();
            let clean = p.trim_start_matches(r"\\?\");
            let _ = std::process::Command::new("explorer.exe")
                .arg(format!("/select,{clean}"))
                .spawn();
        }
    }

    fn render_frame(&mut self) {
        // Check if startup preloaded model already arrived!
        if let Some(rx) = &self.preload_rx {
            if let Ok(out) = rx.try_recv() {
                self.preload_rx = None;
                self.apply_loaded_output(out);
            }
        }

        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().clamp(0.0001, 0.1);
        self.last_frame = now;

        self.fps_frames += 1;
        self.fps_accum += dt;
        if self.fps_accum >= 0.4 {
            self.fps_display = self.fps_frames as f32 / self.fps_accum;
            self.fps_frames = 0;
            self.fps_accum = 0.0;
        }

        let _cam_moved = self.camera.update(dt, self.settings.auto_rotate);

        let Some(gpu) = &mut self.gpu else { return };
        if gpu.config.width == 0 || gpu.config.height == 0 {
            return;
        }

        // Lazily construct wireframe buffers only if wireframe overlay is turned on
        if self.settings.wireframe_overlay {
            if let Some(m) = &self.model {
                gpu.renderer.ensure_wireframes(&gpu.device, m);
            }
        }

        let frame = match gpu.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                return;
            }
            Err(_) => return,
        };
        let frame_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let is_maximized = gpu.window.is_maximized();
        let raw_input = gpu.egui_state.take_egui_input(&gpu.window);
        let mut actions = ui::UiActions::default();
        let full_output = gpu.egui_ctx.run(raw_input, |ctx| {
            actions = draw_ui(
                ctx,
                &mut self.ui_state,
                &mut self.settings,
                self.model.as_ref(),
                &self.siblings,
                self.active_sibling_idx,
                &self.assoc_status,
                self.fps_display,
                self.load_error.as_deref(),
                is_maximized,
            );
        });
        gpu.egui_state
            .handle_platform_output(&gpu.window, full_output.platform_output);
        if !is_maximized && !self.left_dragging && !self.right_dragging && !self.middle_dragging {
            if let Some((cx, cy)) = self.last_cursor {
                if let Some(dir) = hit_test_resize_edge(cx, cy, gpu.config.width, gpu.config.height)
                {
                    gpu.window.set_cursor(resize_cursor(dir));
                }
            }
        }

        let tris = gpu
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        for (id, delta) in &full_output.textures_delta.set {
            gpu.egui_renderer
                .update_texture(&gpu.device, &gpu.queue, *id, delta);
        }

        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [gpu.config.width, gpu.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("MainFrameEncoder"),
            });

        gpu.renderer.render(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &frame_view,
            &self.camera,
            &self.settings,
            &self.node_visibility,
        );

        gpu.egui_renderer
            .update_buffers(&gpu.device, &gpu.queue, &mut encoder, &tris, &screen_desc);
        {
            let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("EguiPass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let mut rpass_static = rpass.forget_lifetime();
            gpu.egui_renderer.render(&mut rpass_static, &tris, &screen_desc);
        }

        gpu.queue.submit(Some(encoder.finish()));
        frame.present();

        for id in &full_output.textures_delta.free {
            gpu.egui_renderer.free_texture(id);
        }

        if actions.open_dialog {
            self.open_file_dialog();
        }
        if let Some(path) = actions.open_path {
            self.request_load_model_async(path);
        }
        if actions.prev_model {
            self.step_sibling(-1);
        }
        if actions.next_model {
            self.step_sibling(1);
        }
        if let Some(preset) = actions.camera_preset {
            if let Some(m) = &self.model {
                self.camera.frame_bounds(m.center, m.radius, preset, false);
            }
        }
        if actions.clear_focus {
            self.ui_state.selected_node = None;
            if let Some(gpu) = &mut self.gpu {
                gpu.renderer.set_highlight_box(&gpu.device, None);
            }
        }
        if let Some(node_id) = actions.toggle_node_vis {
            if let Some(m) = &mut self.model {
                if let Some(node) = m.nodes.get_mut(node_id) {
                    let new_vis = !node.visible;
                    fn set_recursive(
                        nodes: &mut [model::SceneNodeInfo],
                        vis: &mut [bool],
                        id: usize,
                        v: bool,
                    ) {
                        nodes[id].visible = v;
                        if id < vis.len() {
                            vis[id] = v;
                        }
                        let kids = nodes[id].children.clone();
                        for c in kids {
                            set_recursive(nodes, vis, c, v);
                        }
                    }
                    set_recursive(&mut m.nodes, &mut self.node_visibility, node_id, new_vis);
                }
            }
        }
        if let Some(node_id) = actions.focus_node {
            if let Some(m) = &self.model {
                if let Some(node) = m.nodes.get(node_id) {
                    if node.has_bounds {
                        let c = (node.bounds_min + node.bounds_max) * 0.5;
                        let r = ((node.bounds_max - node.bounds_min) * 0.5).length().max(0.05);
                        self.camera.focus_point(c, r);
                        if let Some(gpu) = &mut self.gpu {
                            gpu.renderer.set_highlight_box(
                                &gpu.device,
                                Some((node.bounds_min, node.bounds_max)),
                            );
                        }
                    }
                }
            }
        }
        if actions.save_screenshot {
            self.save_screenshot_dialog();
        }
        if actions.reveal_in_explorer {
            self.reveal_active_in_explorer();
        }
        if actions.register_assoc {
            match file_assoc::register() {
                Ok(st) => {
                    self.assoc_status = st;
                    self.ui_state
                        .set_toast("Registered .glb, .gltf & .fbx in Windows Explorer", false);
                }
                Err(e) => self.ui_state.set_toast(e, true),
            }
        }
        if actions.unregister_assoc {
            match file_assoc::unregister() {
                Ok(st) => {
                    self.assoc_status = st;
                    self.ui_state
                        .set_toast("Removed Windows Explorer 3D file associations", false);
                }
                Err(e) => self.ui_state.set_toast(e, true),
            }
        }
        if actions.window_drag {
            if let Some(gpu) = &self.gpu {
                let _ = gpu.window.drag_window();
            }
        }
        if actions.window_minimize {
            if let Some(gpu) = &self.gpu {
                gpu.window.set_minimized(true);
            }
        }
        if actions.window_toggle_maximize {
            if let Some(gpu) = &self.gpu {
                gpu.window.set_maximized(!gpu.window.is_maximized());
            }
        }
        if actions.window_close {
            std::process::exit(0);
        }
    }
}

fn hit_test_resize_edge(x: f64, y: f64, width: u32, height: u32) -> Option<ResizeDirection> {
    let b = 6.0;
    let w = width as f64;
    let h = height as f64;
    let left = x < b;
    let right = x > w - b;
    let top = y < b;
    let bottom = y > h - b;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (_, true, true, _) => Some(ResizeDirection::NorthEast),
        (true, _, _, true) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        (true, _, _, _) => Some(ResizeDirection::West),
        (_, true, _, _) => Some(ResizeDirection::East),
        (_, _, true, _) => Some(ResizeDirection::North),
        (_, _, _, true) => Some(ResizeDirection::South),
        _ => None,
    }
}

fn resize_cursor(dir: ResizeDirection) -> CursorIcon {
    match dir {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::NsResize,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::EwResize,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::NeswResize,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::NwseResize,
    }
}

impl ApplicationHandler<UserEvent> for FacetApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }

        let mut attrs = Window::default_attributes()
            .with_title("Facet 3D - GLB Viewer")
            .with_inner_size(PhysicalSize::new(1380u32, 860u32))
            .with_min_inner_size(PhysicalSize::new(840u32, 540u32))
            .with_decorations(false)
            .with_visible(false);
        if let Some(icon) = load_window_icon() {
            attrs = attrs.with_window_icon(Some(icon));
        }

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("Failed creating Facet window"),
        );

        let (surface, adapter, device, queue) = create_fast_surface_gpu(window.clone());

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let renderer = SceneRenderer::new(&device, &queue, format, config.width, config.height);

        let egui_ctx = egui::Context::default();
        apply_facet_theme(&egui_ctx);
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let egui_renderer = egui_wgpu::Renderer::new(&device, format, None, 1, false);

        self.gpu = Some(GpuState {
            window: window.clone(),
            surface,
            device,
            queue,
            config,
            renderer,
            egui_ctx,
            egui_state,
            egui_renderer,
        });

        let proxy = self.proxy.clone();
        single_instance::start_listener(move |maybe_path| {
            let _ = proxy.send_event(UserEvent::ExternalOpen(maybe_path));
        });

        // Give the background preloader a brief window so the very first visible frame
        // already displays the 3D model cleanly without empty-state pop-in.
        if let Some(rx) = &self.preload_rx {
            if let Ok(out) = rx.recv_timeout(std::time::Duration::from_millis(160)) {
                self.preload_rx = None;
                self.apply_loaded_output(out);
            }
        }

        // Present the first dark frame into the swapchain BEFORE showing the window
        // so Windows never flashes its default white background.
        self.render_frame();
        if let Some(gpu) = &self.gpu {
            gpu.window.set_visible(true);
            gpu.window.focus_window();
            gpu.window.request_redraw();
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::ExternalOpen(maybe_path) => {
                if let Some(path) = maybe_path {
                    if path.exists() && is_model_path(&path) {
                        self.request_load_model_async(path);
                    }
                }
                if let Some(gpu) = &self.gpu {
                    gpu.window.set_minimized(false);
                    gpu.window.focus_window();
                    gpu.window.request_redraw();
                }
            }
            UserEvent::ModelLoaded(out) => {
                self.apply_loaded_output(*out);
                if let Some(gpu) = &self.gpu {
                    gpu.window.request_redraw();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let mut consumed_by_egui = false;
        if let Some(gpu) = &mut self.gpu {
            let resp = gpu.egui_state.on_window_event(&gpu.window, &event);
            consumed_by_egui = resp.consumed;
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if let Some(gpu) = &mut self.gpu {
                    if new_size.width > 0 && new_size.height > 0 {
                        gpu.config.width = new_size.width;
                        gpu.config.height = new_size.height;
                        gpu.surface.configure(&gpu.device, &gpu.config);
                        gpu.renderer
                            .resize(&gpu.device, new_size.width, new_size.height);
                    }
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
            }
            WindowEvent::DroppedFile(path) => {
                if is_model_path(&path) {
                    self.request_load_model_async(path);
                } else {
                    self.ui_state
                        .set_toast("Please drop a .glb, .gltf, or .fbx 3D model file", true);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                if pressed && button == MouseButton::Left {
                    if let (Some((cx, cy)), Some(gpu)) = (self.last_cursor, &self.gpu) {
                        if !gpu.window.is_maximized() {
                            if let Some(dir) =
                                hit_test_resize_edge(cx, cy, gpu.config.width, gpu.config.height)
                            {
                                let _ = gpu.window.drag_resize_window(dir);
                                return;
                            }
                        }
                    }
                }
                if !pressed {
                    match button {
                        MouseButton::Left => self.left_dragging = false,
                        MouseButton::Right => self.right_dragging = false,
                        MouseButton::Middle => self.middle_dragging = false,
                        _ => {}
                    }
                } else if !consumed_by_egui {
                    match button {
                        MouseButton::Left => self.left_dragging = true,
                        MouseButton::Right => self.right_dragging = true,
                        MouseButton::Middle => self.middle_dragging = true,
                        _ => {}
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if !self.left_dragging && !self.right_dragging && !self.middle_dragging {
                    if let Some(gpu) = &self.gpu {
                        if !gpu.window.is_maximized() {
                            if let Some(dir) = hit_test_resize_edge(
                                position.x,
                                position.y,
                                gpu.config.width,
                                gpu.config.height,
                            ) {
                                gpu.window.set_cursor(resize_cursor(dir));
                            }
                        }
                    }
                }
                if let Some((lx, ly)) = self.last_cursor {
                    let dx = (position.x - lx) as f32;
                    let dy = (position.y - ly) as f32;
                    let vh = self
                        .gpu
                        .as_ref()
                        .map(|g| g.config.height as f32)
                        .unwrap_or(800.0);
                    if self.left_dragging {
                        if self.modifiers.shift_key() {
                            self.settings.env_rotation_deg =
                                (self.settings.env_rotation_deg + dx * 0.45).rem_euclid(360.0);
                        } else {
                            self.camera.orbit(dx, dy);
                        }
                    } else if self.right_dragging || self.middle_dragging {
                        self.camera.pan(dx, dy, vh);
                    }
                }
                self.last_cursor = Some((position.x, position.y));
            }
            WindowEvent::MouseWheel { delta, .. } if !consumed_by_egui => {
                let scroll = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y as f32) * 0.04,
                };
                self.camera.zoom(scroll);
            }
            WindowEvent::KeyboardInput { event: key_ev, .. }
                if key_ev.state == ElementState::Pressed && !consumed_by_egui =>
            {
                let wants_kb = self
                    .gpu
                    .as_ref()
                    .map(|g| g.egui_ctx.wants_keyboard_input())
                    .unwrap_or(false);
                if !wants_kb {
                    if let PhysicalKey::Code(code) = key_ev.physical_key {
                        match code {
                            KeyCode::KeyO if self.modifiers.control_key() => {
                                self.open_file_dialog();
                            }
                            KeyCode::ArrowLeft => self.step_sibling(-1),
                            KeyCode::ArrowRight => self.step_sibling(1),
                            KeyCode::KeyF | KeyCode::KeyR => {
                                if let Some(m) = &self.model {
                                    self.camera
                                        .frame_bounds(m.center, m.radius, CameraPreset::Iso, false);
                                }
                            }
                            KeyCode::Digit1 => {
                                if let Some(m) = &self.model {
                                    self.camera
                                        .frame_bounds(m.center, m.radius, CameraPreset::Iso, false);
                                }
                            }
                            KeyCode::Digit2 => {
                                if let Some(m) = &self.model {
                                    self.camera.frame_bounds(
                                        m.center,
                                        m.radius,
                                        CameraPreset::Front,
                                        false,
                                    );
                                }
                            }
                            KeyCode::Digit3 => {
                                if let Some(m) = &self.model {
                                    self.camera.frame_bounds(
                                        m.center,
                                        m.radius,
                                        CameraPreset::Right,
                                        false,
                                    );
                                }
                            }
                            KeyCode::Digit4 => {
                                if let Some(m) = &self.model {
                                    self.camera
                                        .frame_bounds(m.center, m.radius, CameraPreset::Top, false);
                                }
                            }
                            KeyCode::KeyG => self.settings.show_grid = !self.settings.show_grid,
                            KeyCode::KeyW => {
                                self.settings.wireframe_overlay = !self.settings.wireframe_overlay;
                            }
                            KeyCode::Space => {
                                self.settings.auto_rotate = !self.settings.auto_rotate;
                            }
                            KeyCode::KeyI => {
                                self.ui_state.show_inspector = !self.ui_state.show_inspector;
                            }
                            KeyCode::KeyB => {
                                self.ui_state.show_folder_drawer =
                                    !self.ui_state.show_folder_drawer;
                            }
                            KeyCode::KeyH => self.settings.show_hud = !self.settings.show_hud,
                            KeyCode::KeyP => self.save_screenshot_dialog(),
                            KeyCode::Escape => {
                                self.ui_state.lightbox_texture_idx = None;
                                self.ui_state.selected_node = None;
                                if let Some(gpu) = &mut self.gpu {
                                    gpu.renderer.set_highlight_box(&gpu.device, None);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Poll);
        if let Some(gpu) = &self.gpu {
            gpu.window.request_redraw();
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--register") {
        match file_assoc::register() {
            Ok(_) => std::process::exit(0),
            Err(e) => {
                eprintln!("Registration error: {e}");
                std::process::exit(1);
            }
        }
    }

    if args.iter().any(|a| a == "--unregister") {
        match file_assoc::unregister() {
            Ok(_) => std::process::exit(0),
            Err(e) => {
                eprintln!("Unregistration error: {e}");
                std::process::exit(1);
            }
        }
    }

    if let Some(pos) = args.iter().position(|a| a == "--screenshot") {
        let out_png = args.get(pos + 1).map(PathBuf::from);
        let model_path = extract_cli_model(&args);
        match (model_path, out_png) {
            (Some(mp), Some(op)) => {
                if let Err(e) = run_headless_screenshot(&mp, &op) {
                    eprintln!("Screenshot render failed: {e}");
                    std::process::exit(1);
                }
                std::process::exit(0);
            }
            _ => {
                eprintln!("Usage: facet --screenshot <output.png> <model.glb>");
                std::process::exit(2);
            }
        }
    }

    let initial_file = extract_cli_model(&args);

    // Single-instance check: forward double-clicked .glb directly to running window
    if single_instance::try_forward_to_existing(initial_file.as_ref()) {
        std::process::exit(0);
    }

    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("Failed creating event loop");
    let proxy = event_loop.create_proxy();

    // Start decoding the initial GLB immediately on a background thread in parallel
    // with window creation + Vulkan initialization!
    let (preload_rx, initial_gen) = if let Some(path) = initial_file {
        let (tx, rx) = mpsc::channel();
        let p_proxy = proxy.clone();
        std::thread::spawn(move || {
            let canonical = std::fs::canonicalize(&path).unwrap_or(path);
            let result = load_model(&canonical);
            let siblings = list_sibling_models(&canonical);
            let out = AsyncLoadOutput {
                generation: 1,
                canonical_path: canonical,
                result,
                siblings,
            };
            // Send via channel (checked synchronously at end of resumed()) AND wake event loop
            if tx.send(out).is_ok() {
                // Wake event loop in case resumed() already finished before decode completed
            } else {
                let _ = p_proxy.send_event(UserEvent::ExternalOpen(None));
            }
        });
        (Some(rx), 1u64)
    } else {
        (None, 0u64)
    };

    let mut app = FacetApp::new(preload_rx, initial_gen, proxy);
    event_loop.run_app(&mut app).expect("Event loop error");
}
