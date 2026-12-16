use std::sync::{Arc, Mutex};

use belfast::{Device, OrbitalPointerButton};
use wasm_bindgen::prelude::*;

use crate::scene::Scene;

fn js_error(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

/// Rust owns the scene; JS supplies input, frame timestamps and the pattern atlas.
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
                required_limits: wgpu::Limits::default(),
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
        let device = Device::from_wgpu(gpu, queue, color.format, Some(color.hdr));
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: color.format,
            color_space: color.color_space,
            width: 1,
            height: 1,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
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

    /// CSS dimensions; pointer coordinates and viewport dimensions also use CSS pixels.
    pub fn resize(&mut self, width: u32, height: u32, dpr: f64) -> Result<(), JsValue> {
        if width == 0 || height == 0 {
            self.drawable = false;
            return Ok(());
        }
        if !dpr.is_finite() || dpr <= 0.0 {
            return Err(js_error("Device pixel ratio must be positive and finite"));
        }
        let limit = self.device.gpu().limits().max_texture_dimension_2d as f64;
        let scale = dpr.min(limit / f64::from(width.max(height)));
        let width = (f64::from(width) * scale).round().max(1.0) as u32;
        let height = (f64::from(height) * scale).round().max(1.0) as u32;
        if !self.drawable || self.config.width != width || self.config.height != height {
            self.config.width = width;
            self.config.height = height;
            self.canvas.set_width(width);
            self.canvas.set_height(height);
            self.surface.configure(self.device.gpu(), &self.config);
            self.scene
                .camera
                .set_aspect(width as f32 / height as f32)
                .map_err(js_error)?;
            self.scene.resize(&self.device, width, height);
        }
        self.drawable = true;
        Ok(())
    }

    pub fn frame(&mut self, timestamp_ms: f64) -> Result<(), JsValue> {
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
            return Ok(());
        }
        let (frame, reconfigure) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(())
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(self.device.gpu(), &self.config);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.surface = self
                    .instance
                    .create_surface(wgpu::SurfaceTarget::Canvas(self.canvas.clone()))
                    .map_err(js_error)?;
                self.surface.configure(self.device.gpu(), &self.config);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(js_error("WebGPU surface validation failed"))
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.scene.render(&self.device, &view).map_err(js_error)?;
        self.device.queue().present(frame);
        if reconfigure {
            self.surface.configure(self.device.gpu(), &self.config);
        }
        Ok(())
    }

    #[wasm_bindgen(js_name = setVortexDebug)]
    pub fn set_vortex_debug(&mut self, visible: bool) {
        self.scene.show_vortex = visible;
    }

    #[wasm_bindgen(js_name = setFilament)]
    pub fn set_filament(&mut self, values: &[f32]) -> Result<(), JsValue> {
        if values.len() != 10 || values.iter().any(|v| !v.is_finite()) {
            return Err(js_error("Expected ten finite filament settings"));
        }
        self.scene
            .set_filament(belfast::filament::FilamentSettings {
                origin: [values[0], values[1], values[2]],
                ring_radius: values[3],
                core_radius: values[4],
                updraft: values[5],
                xz_drift: values[6],
                strength: values[7],
                circulation: values[8],
                lifetime: values[9],
            })
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = setParticleSpeed)]
    pub fn set_particle_speed(&mut self, speed: f32) -> Result<(), JsValue> {
        self.scene.set_particle_speed(speed).map_err(js_error)
    }

    #[wasm_bindgen(js_name = setParticleCount)]
    pub fn set_particle_count(&mut self, count: u32) -> Result<(), JsValue> {
        self.scene
            .set_particle_count(&self.device, count)
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = setTrail)]
    pub fn set_trail(&mut self, length: u32, thickness: f32) -> Result<(), JsValue> {
        self.scene.set_trail(length, thickness).map_err(js_error)
    }

    #[wasm_bindgen(js_name = setTrailMaterials)]
    pub fn set_trail_materials(&mut self, amount: f32, scale: f32) -> Result<(), JsValue> {
        self.scene
            .set_trail_materials(amount, scale)
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = setPatternAtlas)]
    pub fn set_pattern_atlas(&mut self, rgba: &[u8]) -> Result<(), JsValue> {
        self.scene
            .set_pattern_atlas(&self.device, rgba)
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = setBillboards)]
    pub fn set_billboards(&mut self, values: &[f32]) -> Result<(), JsValue> {
        if values.len() != 6 || values.iter().any(|v| !v.is_finite()) {
            return Err(js_error("Expected six finite billboard settings"));
        }
        if values[1].fract() != 0.0 {
            return Err(js_error("Billboard particle count must be an integer"));
        }
        self.scene
            .set_billboards(
                &self.device,
                crate::scene::BillboardSettings {
                    count: values[1] as u32,
                    enabled: values[0] > 0.5,
                    size: values[2],
                    speed: values[3],
                    cast_shadow: values[4] > 0.5,
                    receive_shadow: values[5] > 0.5,
                },
            )
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = setPostProcessing)]
    pub fn set_post_processing(&mut self, values: &[f32]) -> Result<(), JsValue> {
        if values.len() != 14 || values.iter().any(|v| !v.is_finite()) {
            return Err(js_error(
                "Expected fourteen finite post-processing settings",
            ));
        }
        self.scene
            .set_post_processing(crate::post::PostSettings {
                ao_enabled: values[0] > 0.5,
                ao_intensity: values[1],
                ao_radius: values[2],
                ao_bias: values[3],
                ao_power: values[4],
                dof_enabled: values[5] > 0.5,
                auto_focus: values[6] > 0.5,
                focus: values[7],
                aperture: values[8],
                max_blur: values[9],
                contrast: values[10],
                grain_enabled: values[11] > 0.5,
                grain_strength: values[12],
                grain_size: values[13],
            })
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = setLighting)]
    pub fn set_lighting(&mut self, brightness: f32, shadow_strength: f32) -> Result<(), JsValue> {
        self.scene
            .set_lighting(brightness, shadow_strength)
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = setVoxelOcclusion)]
    pub fn set_voxel_occlusion(&mut self, enabled: bool, strength: f32) -> Result<(), JsValue> {
        self.scene
            .set_voxel_occlusion(enabled, strength)
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = setVoxelDebug)]
    pub fn set_voxel_debug(&mut self, mode: u32) -> Result<(), JsValue> {
        self.scene.set_voxel_debug(mode).map_err(js_error)
    }

    #[wasm_bindgen(js_name = setPalette)]
    pub fn set_palette(
        &mut self,
        values: &[f32],
        background_index: u32,
        color_offset: f32,
    ) -> Result<(), JsValue> {
        self.scene
            .set_palette(values, background_index, color_offset)
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = setColorWeights)]
    pub fn set_color_weights(&mut self, weights: &[f32]) -> Result<(), JsValue> {
        self.scene.set_color_weights(weights).map_err(js_error)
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
        self.scene.control.pointer_move([x, y], [width, height]);
    }

    #[wasm_bindgen(js_name = pointerUp)]
    pub fn pointer_up(&mut self) {
        self.scene.control.pointer_up(OrbitalPointerButton::Primary);
        self.scene.control.pointer_up(OrbitalPointerButton::Middle);
    }

    pub fn scroll(&mut self, delta: f32) {
        self.scene.control.scroll(delta);
    }

    #[wasm_bindgen(js_name = mouseMove)]
    pub fn mouse_move(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.scene.mouse_move(x, y, width, height);
    }

    #[wasm_bindgen(js_name = clearMouse)]
    pub fn clear_mouse(&mut self) {
        self.scene.clear_mouse();
    }

    #[wasm_bindgen(js_name = setMouseFluid)]
    pub fn set_mouse_fluid(&mut self, values: &[f32]) -> Result<(), JsValue> {
        if values.len() != 11
            || values.iter().any(|value| !value.is_finite())
            || !matches!(values[0], 0.0 | 1.0)
            || values[7].fract() != 0.0
            || !(1.0..=80.0).contains(&values[7])
        {
            return Err(js_error("Expected eleven finite mouse fluid settings, enabled 0/1 and integer pressure steps 1..80"));
        }
        self.scene
            .set_mouse_fluid(crate::mouse::MouseFluidSettings {
                enabled: values[0] == 1.0,
                strength: values[1],
                radius: values[2],
                influence: values[3],
                volume_size: values[4],
                hit_radius: values[9],
                hit_height: values[10],
                solver: belfast::fluid3D::FluidSettings {
                    velocity_dissipation: values[5],
                    pressure_dissipation: values[6],
                    pressure_iterations: values[7] as u32,
                    vorticity: values[8],
                    ..Default::default()
                },
            })
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = clearFluid)]
    pub fn clear_fluid(&mut self) {
        self.scene.clear_fluid();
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
