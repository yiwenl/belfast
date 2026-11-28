use std::sync::{Arc, Mutex};

use belfast::{Device, EnvironmentMap, OrbitalPointerButton};
use wasm_bindgen::prelude::*;

use crate::{scene::Scene, window::Window};

fn js_error(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

/// A complete Rust-owned scene. JS supplies browser events and frame timestamps only.
#[wasm_bindgen]
pub struct ExperimentApp {
    scene: Scene,
    surface: wgpu::Surface<'static>,
    instance: wgpu::Instance,
    device: Device,
    canvas: web_sys::HtmlCanvasElement,
    config: wgpu::SurfaceConfiguration,
    drawable: bool,
    last_frame_ms: Option<f64>,
    gpu_error: Arc<Mutex<Option<String>>>,
}

#[wasm_bindgen]
impl ExperimentApp {
    pub async fn create(canvas: web_sys::HtmlCanvasElement) -> Result<ExperimentApp, JsValue> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
            .map_err(js_error)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await
            .map_err(js_error)?;
        let (gpu, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("ExperimentDevice"),
                required_limits: wgpu::Limits::downlevel_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(js_error)?;
        let gpu_error = Arc::new(Mutex::new(None));
        let pending = gpu_error.clone();
        gpu.on_uncaptured_error(Arc::new(move |error| {
            *pending.lock().unwrap() = Some(error.to_string());
        }));
        let pending = gpu_error.clone();
        gpu.set_device_lost_callback(move |reason, message| {
            *pending.lock().unwrap() = Some(format!("WebGPU device lost ({reason:?}): {message}"));
        });
        let capabilities = surface.get_capabilities(&adapter);
        if capabilities.formats.is_empty() && capabilities.format_capabilities.is_empty() {
            return Err(js_error("Canvas has no supported WebGPU surface format"));
        }
        let color = belfast::pick_surface_color(&capabilities, false);
        let alpha_mode = capabilities
            .alpha_modes
            .first()
            .copied()
            .ok_or_else(|| js_error("Canvas has no supported alpha mode"))?;
        // Let the attachment encode after blending so fog composites in linear RGB.
        let view_format = color.format.add_srgb_suffix();
        let device = Device::from_wgpu(gpu, queue, view_format, Some(color.hdr));
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: color.format,
            color_space: color.color_space,
            width: 1,
            height: 1,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![view_format],
        };
        let scene = Scene::new(&device).map_err(js_error)?;
        Ok(Self {
            scene,
            surface,
            instance,
            device,
            canvas,
            config,
            drawable: false,
            last_frame_ms: None,
            gpu_error,
        })
    }

    /// Width and height are CSS pixels. The render scale sets drawing-buffer pixels per CSS pixel.
    pub fn resize(&mut self, width: u32, height: u32, render_scale: f64) -> Result<(), JsValue> {
        if width == 0 || height == 0 {
            self.drawable = false;
            return Ok(());
        }
        if !render_scale.is_finite() || render_scale <= 0.0 {
            return Err(js_error("Canvas render scale must be positive and finite"));
        }
        let limit = self.device.gpu().limits().max_texture_dimension_2d as f64;
        let scale = render_scale.min(limit / f64::from(width.max(height)));
        let width = (f64::from(width) * scale).round().max(1.0) as u32;
        let height = (f64::from(height) * scale).round().max(1.0) as u32;
        if !self.drawable || self.config.width != width || self.config.height != height {
            self.config.width = width;
            self.config.height = height;
            self.canvas.set_width(width);
            self.canvas.set_height(height);
            self.surface.configure(self.device.gpu(), &self.config);
            self.scene
                .resize(&self.device, width, height)
                .map_err(js_error)?;
        }
        self.drawable = true;
        Ok(())
    }

    pub fn frame(&mut self, timestamp_ms: f64) -> Result<bool, JsValue> {
        if !timestamp_ms.is_finite() || timestamp_ms < 0.0 {
            return Err(js_error(
                "Frame timestamp must be finite, non-negative milliseconds",
            ));
        }
        if let Some(error) = self.gpu_error.lock().unwrap().take() {
            return Err(js_error(error));
        }
        let previous = self.last_frame_ms.unwrap_or(timestamp_ms);
        let delta_seconds = ((timestamp_ms - previous) * 0.001).clamp(0.0, 0.1) as f32;
        self.last_frame_ms = Some(timestamp_ms.max(previous));
        self.scene.update(&self.device, delta_seconds, timestamp_ms);
        if !self.drawable {
            return Ok(false);
        }
        let (frame, reconfigure) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(self.device.gpu(), &self.config);
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.surface = self
                    .instance
                    .create_surface(wgpu::SurfaceTarget::Canvas(self.canvas.clone()))
                    .map_err(js_error)?;
                self.surface.configure(self.device.gpu(), &self.config);
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(js_error("WebGPU surface validation failed"));
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor {
                format: Some(self.device.format()),
                ..Default::default()
            });
        self.scene.render(&self.device, &view);
        self.device.queue().present(frame);
        if reconfigure {
            self.surface.configure(self.device.gpu(), &self.config);
        }
        Ok(true)
    }

    #[wasm_bindgen(js_name = pointerDown)]
    pub fn pointer_down(&mut self, x: f32, y: f32, button: u16, pan: bool) {
        let button = match button {
            0 => OrbitalPointerButton::Primary,
            1 => OrbitalPointerButton::Middle,
            _ => return,
        };
        self.scene.control.pointer_down([x, y], button, pan);
    }

    #[wasm_bindgen(js_name = pointerMove)]
    pub fn pointer_move(&mut self, x: f32, y: f32, width: f32, height: f32) {
        let radius = self.scene.control.radius();
        let half_height = if self.scene.orthographic {
            self.scene.ortho_bound
        } else {
            radius * (self.scene.camera.fovy_radians() * 0.5).tan()
        };
        self.scene
            .control
            .pointer_move([x, y], [width, height * radius / half_height]);
    }

    #[wasm_bindgen(js_name = pointerUp)]
    pub fn pointer_up(&mut self) {
        self.scene.control.pointer_up(OrbitalPointerButton::Primary);
        self.scene.control.pointer_up(OrbitalPointerButton::Middle);
    }

    pub fn scroll(&mut self, delta: f32) {
        if !delta.is_finite() {
            return;
        }
        if self.scene.orthographic {
            let scale = (delta * 0.002).clamp(-80.0, 80.0).exp();
            self.scene.set_ortho_bound(self.scene.ortho_bound * scale);
        } else {
            self.scene.control.scroll(delta);
        }
    }

    #[wasm_bindgen(js_name = resetTerrain)]
    pub fn reset_terrain(&mut self, heights: &[f32], seeds: &[u32]) -> Result<(), JsValue> {
        if heights.len() != (crate::scene::GRID * crate::scene::GRID) as usize
            || seeds.len() != crate::scene::DROPLETS as usize
            || heights
                .iter()
                .any(|h| !h.is_finite() || *h < 0.0 || *h > 1000.0)
        {
            return Err(js_error("Invalid height field or droplet seeds"));
        }
        self.scene.reset(&self.device, heights, seeds);
        Ok(())
    }

    #[wasm_bindgen(js_name = setErosion)]
    pub fn set_erosion(&mut self, values: &[f32]) -> Result<(), JsValue> {
        if values.len() != 10
            || values.iter().any(|v| !v.is_finite())
            || !(0.0..=1.0).contains(&values[0])
            || !(0.1..=20.0).contains(&values[1])
            || !(0.0..=1.0).contains(&values[2])
            || !(0.0..=1.0).contains(&values[3])
            || !(0.001..=0.2).contains(&values[4])
            || !(0.1..=20.0).contains(&values[5])
            || !(0.1..=5.0).contains(&values[6])
            || !(10.0..=500.0).contains(&values[7])
            || !(0.0..=0.25).contains(&values[8])
            || !(0.0..=1.0).contains(&values[9])
        {
            return Err(js_error("Invalid erosion settings"));
        }
        self.scene.set_erosion(&self.device, values);
        Ok(())
    }

    #[wasm_bindgen(js_name = setView)]
    pub fn set_view(&mut self, values: &[f32]) -> Result<(), JsValue> {
        if !(28..=29).contains(&values.len()) || values.iter().any(|v| !v.is_finite()) {
            return Err(js_error("Invalid view settings"));
        }
        self.scene.light_yaw = values[0];
        self.scene.light_pitch = values[1].clamp(5.0, 85.0);
        self.scene.shadows = values[2] > 0.5;
        self.scene.show_heightmap = values[3] > 0.5;
        self.scene.debug_mode = values[4].clamp(0.0, 4.0);
        self.scene.debug_gain = values[5].clamp(0.1, 10.0);
        self.scene.show_initial = values[6] > 0.5;
        self.scene.terrain_height = values[7].clamp(0.5, 5.0);
        self.scene.steps_per_frame = (values[8] as u32).clamp(1, 16);
        self.scene.step_limit = (values[9] as u32).min(50000);
        self.scene.roughness = values[10].clamp(0.0, 1.0);
        self.scene.env_gain = values[11].clamp(0.0, 2.0);
        self.scene.metallic = values[12].clamp(0.0, 1.0);
        self.scene.mesh_color = [
            values[13].clamp(0.0, 1.0),
            values[14].clamp(0.0, 1.0),
            values[15].clamp(0.0, 1.0),
            1.0,
        ];
        self.scene.area_intensity = values[16].clamp(0.0, 20.0);
        self.scene.area_shadows = values[17] > 0.5;
        self.scene.fast_area_shadows = values[18] > 0.5;
        let detail_enabled = values[19] > 0.5;
        self.scene.height_detail = [
            if detail_enabled { values[20].clamp(0.0, 0.25) } else { 0.0 },
            values[21].clamp(0.5, 6.0),
            if detail_enabled { values[27].clamp(0.0, 2.0) } else { 0.0 },
            0.0,
        ];
        self.scene.fog_enabled = values[22] > 0.5;
        self.scene.fog_intensity = values[23].clamp(0.0, 0.1);
        self.scene.fog_speed = values[24].clamp(0.0, 0.1);
        self.scene.fog_frequency = values[25].clamp(0.2, 3.0);
        self.scene.fog_spread_degrees = values[26].clamp(0.0, 45.0);
        self.scene.fog_half_resolution = values.get(28).is_some_and(|v| *v > 0.5);
        Ok(())
    }

    #[wasm_bindgen(js_name = setPostProcessing)]
    pub fn set_post_processing(&mut self, values: &[f32]) -> Result<(), JsValue> {
        if values.len() != 16 || values.iter().any(|v| !v.is_finite()) {
            return Err(js_error("Invalid post-processing settings"));
        }
        let post = &mut self.scene.post.settings;
        post.ao_enabled = values[0] > 0.5;
        post.ao_intensity = values[1].clamp(0.0, 2.0);
        post.ao_radius = values[2].clamp(0.02, 2.0);
        post.ao_bias = values[3].clamp(0.0, 0.1);
        post.ao_power = values[4].clamp(0.5, 4.0);
        post.dof_enabled = values[5] > 0.5;
        post.focus = values[6].clamp(0.1, 80.0);
        post.aperture = values[7].clamp(0.0, 0.1);
        post.max_blur = values[8].clamp(0.0, 32.0);
        post.bloom_enabled = values[9] > 0.5;
        post.bloom_intensity = values[10].clamp(0.0, 0.3);
        post.bloom_radius = values[11].clamp(0.0, 1.0);
        post.bloom_threshold = values[12].clamp(0.0, 1.0);
        post.grain_enabled = values[13] > 0.5;
        post.grain_intensity = values[14].clamp(0.0, 0.35);
        post.grain_size = values[15].clamp(1.0, 4.0);
        Ok(())
    }

    #[wasm_bindgen(js_name = setDust)]
    pub fn set_dust(
        &mut self,
        count: u32,
        intensity: f32,
        radius: f32,
        speed: f32,
        spread: f32,
    ) -> Result<(), JsValue> {
        if count > 262_144
            || !(0.0..=1.5).contains(&intensity)
            || !(0.002..=0.04).contains(&radius)
            || !(0.0..=0.2).contains(&speed)
            || !(0.2..=6.0).contains(&spread)
        {
            return Err(js_error("Invalid dust settings"));
        }
        self.scene.dust_count = count;
        self.scene.dust_intensity = intensity;
        self.scene.dust_radius = radius;
        self.scene.dust_speed = speed;
        self.scene.dust_spread = spread;
        Ok(())
    }

    #[wasm_bindgen(js_name = setWindow)]
    pub fn set_window(
        &mut self,
        x: f32,
        y: f32,
        z: f32,
        width: f32,
        height: f32,
    ) -> Result<(), JsValue> {
        if [x, y, z, width, height].iter().any(|v| !v.is_finite())
            || [x, y, z].iter().any(|v| !(-12.0..=12.0).contains(v))
            || !(0.05..=24.0).contains(&width)
            || !(0.05..=24.0).contains(&height)
        {
            return Err(js_error("Invalid window position or size"));
        }
        self.scene.window = Window::rectangle(x, y, z, width, height);
        Ok(())
    }

    #[wasm_bindgen(js_name = setWindowCorners)]
    pub fn set_window_corners(&mut self, xy: &[f32], z: f32) {
        if let Some(window) = Window::from_corners(xy, z) {
            self.scene.window = window;
        }
    }

    #[wasm_bindgen(js_name = setEnvironment)]
    pub fn set_environment(&mut self, bytes: &[u8]) -> Result<Vec<f32>, JsValue> {
        let map = EnvironmentMap::from_radiance_hdr(bytes)
            .map_err(|error| js_error(error.to_string()))?;
        Ok(self.scene.set_environment(&self.device, &map).to_vec())
    }

    #[wasm_bindgen(js_name = setDetailMap)]
    pub fn set_detail_map(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), JsValue> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| js_error("Invalid detail map dimensions"))?;
        if width == 0 || height == 0 || rgba.len() != expected {
            return Err(js_error("Invalid detail map buffer"));
        }
        self.scene.set_detail_map(&self.device, width, height, rgba);
        Ok(())
    }

    #[wasm_bindgen(js_name = setPaused)]
    pub fn set_paused(&mut self, paused: bool) {
        self.scene.paused = paused;
    }

    pub fn advance(&mut self, steps: u32) {
        self.scene.advance(steps);
    }
    pub fn steps(&self) -> u32 {
        self.scene.steps
    }

    #[wasm_bindgen(js_name = setCamera)]
    pub fn set_camera(&mut self, yaw: f32, pitch: f32, radius: f32) {
        if !yaw.is_finite() || !pitch.is_finite() || !radius.is_finite() {
            return;
        }
        self.scene.control.snap_yaw(yaw.to_radians());
        self.scene
            .control
            .snap_pitch(pitch.clamp(0.0, 89.99).to_radians());
        self.scene.control.snap_radius(radius);
    }

    #[wasm_bindgen(js_name = setProjection)]
    pub fn set_projection(
        &mut self,
        orthographic: bool,
        fov: f32,
        bound: f32,
    ) -> Result<(), JsValue> {
        if !fov.is_finite() || !bound.is_finite() {
            return Err(js_error("Invalid camera projection settings"));
        }
        self.scene
            .camera
            .set_fovy_radians(fov.clamp(25.0, 90.0).to_radians())
            .map_err(js_error)?;
        self.scene.orthographic = orthographic;
        self.scene.set_ortho_bound(bound);
        Ok(())
    }

    #[wasm_bindgen(js_name = cameraState)]
    pub fn camera_state(&self) -> Vec<f32> {
        let control = &self.scene.control;
        let center = control.center();
        vec![
            control.yaw().to_degrees(),
            control.pitch().to_degrees(),
            control.radius(),
            center[0],
            center[1],
            center[2],
            self.scene.ortho_bound,
        ]
    }

    #[wasm_bindgen(js_name = resetCamera)]
    pub fn reset_camera(&mut self) -> Result<(), JsValue> {
        self.scene.control = Scene::default_orbit().map_err(js_error)?;
        self.set_projection(
            self.scene.orthographic,
            Scene::DEFAULT_FOV_DEGREES,
            Scene::DEFAULT_ORTHO_BOUND,
        )
    }

    #[wasm_bindgen(js_name = readHeights)]
    pub fn read_heights(&self) -> js_sys::Promise {
        read_buffer(
            &self.device,
            self.scene.display_terrain.gpu(),
            self.scene.display_terrain.size(),
        )
    }

    #[wasm_bindgen(js_name = setSkeleton)]
    pub fn set_skeleton(&mut self, points: &[f32], timestamp_ms: f64) -> Result<(), JsValue> {
        self.scene
            .skeleton
            .set(points, timestamp_ms)
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = clearSkeleton)]
    pub fn clear_skeleton(&mut self) {
        self.scene.skeleton.clear();
    }
}

fn read_buffer(device: &Device, source: &wgpu::Buffer, bytes: u64) -> js_sys::Promise {
    let staging = device.gpu().create_buffer(&wgpu::BufferDescriptor {
        label: Some("MountainExportReadback"),
        size: bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.gpu().create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(source, 0, &staging, 0, bytes);
    device.queue().submit([encoder.finish()]);
    let mapped = staging.clone();
    js_sys::Promise::new(&mut move |resolve, reject| {
        let buffer = mapped.clone();
        staging
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| match result {
                Ok(()) => {
                    let range = match buffer.slice(..).get_mapped_range() {
                        Ok(range) => range,
                        Err(error) => {
                            let _ = reject.call1(&JsValue::UNDEFINED, &js_error(error));
                            buffer.unmap();
                            return;
                        }
                    };
                    let floats: &[f32] = bytemuck::cast_slice(&range);
                    let data = js_sys::Float32Array::from(floats);
                    drop(range);
                    buffer.unmap();
                    let _ = resolve.call1(&JsValue::UNDEFINED, &data);
                }
                Err(error) => {
                    let _ = reject.call1(&JsValue::UNDEFINED, &js_error(error));
                }
            });
    })
}
