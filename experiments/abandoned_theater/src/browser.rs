use std::sync::{Arc, Mutex};

use belfast::Device;
use wasm_bindgen::prelude::*;

use crate::scene::Scene;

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
    last_frame: Option<f64>,
    drag: Option<([f32; 2], bool)>,
    gpu_error: Arc<Mutex<Option<String>>>,
}

#[wasm_bindgen]
impl ExperimentApp {
    pub async fn create(
        canvas: web_sys::HtmlCanvasElement,
        glb: Vec<u8>,
        lightmap: Vec<u8>,
        metadata: String,
    ) -> Result<ExperimentApp, JsValue> {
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
                label: Some("TheaterDevice"),
                required_limits: wgpu::Limits::downlevel_defaults(),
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
        let mut color = belfast::pick_surface_color(&capabilities, true);
        let alpha_mode = capabilities
            .alpha_modes
            .first()
            .copied()
            .ok_or_else(|| js_error("Canvas has no supported alpha mode"))?;
        let mut config = wgpu::SurfaceConfiguration {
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
        // WebGPU reports a rejected configure() as Lost on the first frame. Check
        // before building the display pipeline, whose format must match the canvas.
        if color.hdr {
            surface.configure(&gpu, &config);
            if matches!(
                surface.get_current_texture(),
                wgpu::CurrentSurfaceTexture::Lost
            ) {
                color = belfast::pick_surface_color(&capabilities, false);
                config.format = color.format;
                config.color_space = color.color_space;
            }
        }
        let device = Device::from_wgpu(gpu, queue, color.format, Some(color.hdr));
        let scene = Scene::new(&device, &glb, &lightmap, &metadata).map_err(js_error)?;
        Ok(Self {
            scene,
            surface,
            instance,
            device,
            canvas,
            config,
            drawable: false,
            last_frame: None,
            drag: None,
            gpu_error,
        })
    }

    #[wasm_bindgen(js_name = hdrCanvas)]
    pub fn hdr_canvas(&self) -> bool {
        self.device.hdr()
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
        let last = self
            .last_frame
            .replace(timestamp_ms)
            .unwrap_or(timestamp_ms);
        let dt = ((timestamp_ms - last) * 0.001) as f32;
        self.scene
            .render(&self.device, &view, dt.clamp(0.0, 1.0 / 30.0))
            .map_err(js_error)?;
        self.device.queue().present(frame);
        if reconfigure {
            self.surface.configure(self.device.gpu(), &self.config);
        }
        Ok(())
    }

    #[wasm_bindgen(js_name = pointerDown)]
    pub fn pointer_down(&mut self, x: f32, y: f32, button: u16, pan: bool) {
        if button <= 1 && x.is_finite() && y.is_finite() {
            self.leave();
            self.drag = Some(([x, y], pan || button == 1));
        }
    }

    #[wasm_bindgen(js_name = pointerMove)]
    pub fn pointer_move(&mut self, x: f32, y: f32, width: f32, height: f32) {
        if let Some((previous, pan)) = &mut self.drag {
            if width <= 0.0 || height <= 0.0 || !x.is_finite() || !y.is_finite() {
                return;
            }
            let dx = (x - previous[0]) / width;
            let dy = (y - previous[1]) / height;
            *previous = [x, y];
            if *pan {
                self.scene.camera.pan(dx, dy);
            } else {
                self.scene.camera.orbit(dx, dy);
            }
        }
    }

    #[wasm_bindgen(js_name = pointerUp)]
    pub fn pointer_up(&mut self) {
        self.drag = None;
    }

    pub fn scroll(&mut self, delta: f32) {
        self.leave();
        self.scene.camera.zoom(delta);
    }

    #[wasm_bindgen(js_name = setPreset)]
    pub fn set_preset(&mut self, stage: bool) {
        self.leave();
        self.scene.camera.set_preset(stage);
    }

    #[wasm_bindgen(js_name = setFov)]
    pub fn set_fov(&mut self, degrees: f32) {
        self.leave();
        self.scene.camera.set_fov(degrees);
    }

    pub fn hover(&mut self, x: f32, y: f32, width: f32, height: f32) {
        if self.drag.is_none() {
            self.scene.particles.mouse.move_to(x, y, width, height);
        }
    }

    pub fn leave(&mut self) {
        self.scene.particles.mouse.clear();
    }

    #[wasm_bindgen(js_name = setParticles)]
    pub fn set_particles(&mut self, json: &str) -> Result<(), JsValue> {
        self.scene.particles.set_particles(json).map_err(js_error)
    }

    #[wasm_bindgen(js_name = setFluid)]
    pub fn set_fluid(
        &mut self,
        enabled: bool,
        force: f32,
        radius: f32,
        influence: f32,
        vorticity: f32,
    ) -> Result<(), JsValue> {
        self.scene
            .particles
            .set_fluid(enabled, force, radius, influence, vorticity)
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = clearFluid)]
    pub fn clear_fluid(&mut self) {
        self.scene.particles.clear_fluid();
    }

    #[wasm_bindgen(js_name = setEffects)]
    pub fn set_effects(&mut self, json: &str) -> Result<(), JsValue> {
        self.scene.effects = crate::scene::Effects::parse(json).map_err(js_error)?;
        Ok(())
    }
}
