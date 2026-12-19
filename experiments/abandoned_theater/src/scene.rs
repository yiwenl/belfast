use crate::{
    camera::{Camera, Cameras},
    fog::Fog,
    light_volume::LightVolume,
    model::{Model, Vertex},
    particles::Particles,
    post::Post,
};
use belfast::{
    BelfastResult, BindGroup, Buffer, BufferUsage, Device, Draw, DrawOptions, Mesh,
    MeshIndexFormat, RenderPassOptions, RenderTarget, RenderTargetOptions, Texture, TextureOptions,
    VertexAttributeDescriptor, VertexBufferBinding,
};
use bytemuck::{Pod, Zeroable};
use image::RgbaImage;
use serde::Deserialize;

pub(crate) const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub(crate) const SAMPLES: u32 = 4;

#[derive(Deserialize)]
pub struct Effects {
    pub lightmap: f32,
    pub specular: f32,
    pub other_crts: f32,
    pub light_enabled: bool,
    pub light_strength: f32,
    pub light_radius: f32,
    pub fog_enabled: bool,
    pub fog_density: f32,
    pub screen_beams: f32,
    pub particle_scatter: f32,
    pub fog_speed: f32,
    pub hdr_output: bool,
    pub hdr_peak: f32,
    pub bloom_enabled: bool,
    pub bloom_intensity: f32,
    pub bloom_radius: f32,
    pub bloom_threshold: f32,
    pub exposure: f32,
    pub grain: f32,
}

impl Effects {
    pub fn parse(json: &str) -> Result<Self, String> {
        let value: Self =
            serde_json::from_str(json).map_err(|e| format!("Theater effects: {e}"))?;
        if ![
            value.lightmap,
            value.specular,
            value.other_crts,
            value.fog_speed,
            value.bloom_threshold,
        ]
        .iter()
        .all(|v| (0.0..=4.0).contains(v))
            || ![
                value.light_strength,
                value.screen_beams,
                value.particle_scatter,
            ]
            .iter()
            .all(|v| (0.0..=5.0).contains(v))
            || !(0.25..=5.0).contains(&value.light_radius)
            || !(0.0..=0.2).contains(&value.fog_density)
            || !(1.0..=6.0).contains(&value.hdr_peak)
            || !(0.0..=1.0).contains(&value.bloom_intensity)
            || !(0.0..=1.0).contains(&value.bloom_radius)
            || !(0.01..=4.0).contains(&value.exposure)
            || !(0.0..=0.2).contains(&value.grain)
        {
            return Err("Theater effect out of range".into());
        }
        Ok(value)
    }
}

#[derive(Deserialize)]
struct Metadata {
    cameras: Cameras,
    stage_y: f32,
    screens: Vec<Screen>,
    lightmap: Lightmap,
}

#[derive(Deserialize)]
struct Lightmap {
    resolution: [u32; 2],
    uv_set: u32,
    encoding: String,
    max_range: f32,
}

#[derive(Deserialize)]
struct Screen {
    id: u32,
    role: String,
    center: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    normal: [f32; 3],
    width: f32,
    height: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Rectangle {
    pub center: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    pub normal: [f32; 3],
    stage_y: f32,
}

impl Screen {
    fn rectangle(&self, stage_y: f32, radiance: f32) -> Rectangle {
        let pack = |[x, y, z]: [f32; 3], w| [x, y, z, w];
        Rectangle {
            center: pack(self.center, radiance),
            right: pack(self.right, self.width * 0.5),
            up: pack(self.up, self.height * 0.5),
            normal: self.normal,
            stage_y,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    view_projection: [f32; 16],
    eye: [f32; 4],
    // Lightmap strength, specular gain and the two glTF normal scales.
    surface: [f32; 4],
    lights: [Rectangle; 6],
    inverse_view_projection: [f32; 16],
    fog: [f32; 4],
    volume: [f32; 4],
}

pub struct Scene {
    pub camera: Camera,
    pub effects: Effects,
    pub particles: Particles,
    mesh: Mesh,
    draw: Draw,
    group: BindGroup,
    uniforms: Uniforms,
    uniform_buffer: Buffer,
    hdr: RenderTarget,
    volume: LightVolume,
    fog: Fog,
    post: Post,
    time: f32,
}

fn theater_mesh(device: &Device, model: &Model) -> BelfastResult<Mesh> {
    let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2, 4 => Uint32, 5 => Float32];
    let mut mesh =
        Mesh::new(model.vertices.len() as u32)?.add_vertex_buffer(VertexBufferBinding {
            buffer: Buffer::from_data(
                device,
                &model.vertices,
                BufferUsage::vertex(),
                "Theater vertices",
            ),
            array_stride: size_of::<Vertex>() as u64,
            attributes: attributes
                .into_iter()
                .map(|a| VertexAttributeDescriptor {
                    shader_location: a.shader_location,
                    offset: a.offset,
                    format: a.format,
                })
                .collect(),
            slot: None,
            step_mode: None,
        })?;
    mesh.set_index_buffer(
        Buffer::from_data(
            device,
            &model.indices,
            BufferUsage::index(),
            "Theater indices",
        ),
        model.indices.len() as u32,
        MeshIndexFormat::Uint32,
    )?;
    Ok(mesh)
}

// Layer 0 is the auditorium, layer 1 the stage. Only floor UVs tile.
fn floor_map(
    device: &Device,
    layers: [&RgbaImage; 2],
    format: wgpu::TextureFormat,
    name: &str,
) -> Result<wgpu::TextureView, String> {
    let (width, height) = layers[0].dimensions();
    if layers[1].dimensions() != (width, height) {
        return Err(format!("Mismatched floor texture sizes for {name}"));
    }
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 2,
    };
    let texture = device.gpu().create_texture(&wgpu::TextureDescriptor {
        label: Some(name),
        size,
        mip_level_count: size.max_mips(wgpu::TextureDimension::D2),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (layer, image) in layers.into_iter().enumerate() {
        let mut mip = std::borrow::Cow::Borrowed(image);
        for level in 0..texture.mip_level_count() {
            let (w, h) = mip.dimensions();
            device.queue().write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: layer as u32,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                mip.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            if level + 1 < texture.mip_level_count() {
                mip = std::borrow::Cow::Owned(image::imageops::thumbnail(
                    &*mip,
                    (w / 2).max(1),
                    (h / 2).max(1),
                ));
            }
        }
    }
    Ok(texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    }))
}

pub(crate) fn entry(binding: u32, resource: wgpu::BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource }
}

impl Scene {
    pub fn new(
        device: &Device,
        glb: &[u8],
        lightmap_png: &[u8],
        metadata: &str,
    ) -> Result<Self, String> {
        let Metadata {
            cameras,
            stage_y,
            screens,
            lightmap,
        } = serde_json::from_str(metadata).map_err(|e| format!("crt_screens.json: {e}"))?;
        let mut heroes = screens.iter().filter(|s| s.role == "hero");
        let hero = heroes.next().ok_or("Missing hero CRT")?;
        if hero.id != 15 || heroes.next().is_some() || hero.width <= 0.0 || hero.height <= 0.0 {
            return Err("Expected CRT #15 as the only particle emitter".into());
        }
        // Glass, reflections and fog share the same radiance. Slot zero is always #15.
        let emitter = hero.rectangle(stage_y, 24.0);
        let others = screens.iter().filter(|s| s.role == "lit");
        let lights = std::iter::once(emitter)
            .chain(others.map(|s| s.rectangle(stage_y, 0.0)))
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| "Expected six emitting CRTs")?;
        let atlas = image::load_from_memory_with_format(lightmap_png, image::ImageFormat::Png)
            .map_err(|e| format!("Theater lightmap: {e}"))?;
        if lightmap.encoding != "sqrt_rgbm"
            || lightmap.uv_set != 1
            || lightmap.resolution != [atlas.width(), atlas.height()]
            || lightmap.max_range <= 0.0
            || !atlas.color().has_alpha()
        {
            return Err(
                "Expected an RGBA sqrt-RGBM lightmap on TEXCOORD_1 matching crt_screens.json"
                    .into(),
            );
        }
        let linear = wgpu::TextureFormat::Rgba8Unorm;
        let baked = Texture::from_rgba8(
            device,
            atlas.width(),
            atlas.height(),
            &atlas.into_rgba8(),
            TextureOptions {
                label: "Theater sqrt-RGBM".into(),
                format: linear,
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        let model = Model::load(glb)?;
        let mesh = theater_mesh(device, &model).map_err(|e| e.to_string())?;
        let [a, b] = &model.floors;
        let albedo = floor_map(
            device,
            [&a.albedo, &b.albedo],
            wgpu::TextureFormat::Rgba8UnormSrgb,
            "Floor albedo",
        )?;
        let normal = floor_map(device, [&a.normal, &b.normal], linear, "Floor normals")?;
        let roughness = floor_map(
            device,
            [&a.roughness, &b.roughness],
            linear,
            "Floor roughness",
        )?;
        let sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Floor repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });

        let uniforms = Uniforms {
            view_projection: [0.0; 16],
            eye: [0.0, 0.0, 0.0, lightmap.max_range],
            surface: [1.0, 1.0, a.normal_scale, b.normal_scale],
            lights,
            inverse_view_projection: [0.0; 16],
            fog: [0.0; 4],
            volume: [0.0; 4],
        };
        let uniform_buffer = Buffer::create(
            device,
            size_of::<Uniforms>() as u64,
            BufferUsage::uniform(),
            "Theater uniforms",
        );
        let hdr = RenderTarget::create(
            device,
            RenderTargetOptions {
                label: "Theater HDR".into(),
                format: Some(HDR),
                with_depth: true,
                depth_texture_usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                sample_count: SAMPLES,
                ..Default::default()
            },
        );
        let mut options = DrawOptions::new("Theater", HDR);
        options.multisample.count = SAMPLES;
        options.depth_stencil = Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24Plus,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        });
        let volume = LightVolume::new(device, &uniform_buffer);
        let source = concat!(
            include_str!("scene.wgsl"),
            "\n",
            include_str!("theater.wgsl")
        );
        let draw = Draw::new(device, source, &mesh, options);
        use wgpu::BindingResource::{Sampler, TextureView};
        let group = BindGroup::create(
            device,
            &draw.get_bind_group_layout(0),
            &[
                entry(0, uniform_buffer.gpu().as_entire_binding()),
                entry(1, TextureView(baked.view())),
                entry(2, Sampler(baked.sampler())),
                entry(3, TextureView(&albedo)),
                entry(4, TextureView(&normal)),
                entry(5, TextureView(&roughness)),
                entry(6, Sampler(&sampler)),
                entry(7, TextureView(&volume.view)),
                entry(8, Sampler(&volume.sampler)),
            ],
            "Theater materials",
        );
        let fog = Fog::new(device, &hdr, &uniform_buffer, &volume)?;
        let post = Post::new(device, &hdr)?;
        Ok(Self {
            camera: Camera::new(cameras, 1.0),
            effects: Effects::parse(include_str!("../web/effects.json"))?,
            particles: Particles::new(device, emitter, &uniform_buffer, &volume.sources)?,
            mesh,
            draw,
            group,
            uniforms,
            uniform_buffer,
            hdr,
            volume,
            fog,
            post,
            time: 0.0,
        })
    }

    pub fn resize(&mut self, device: &Device, width: u32, height: u32) {
        self.camera.set_aspect(width as f32 / height as f32);
        self.particles.mouse.clear();
        self.hdr.resize(width, height);
        self.fog
            .resize(device, &self.hdr, &self.uniform_buffer, &self.volume);
        self.post.resize(device, &self.hdr);
    }

    pub fn render(
        &mut self,
        device: &Device,
        view: &wgpu::TextureView,
        dt: f32,
    ) -> Result<(), String> {
        self.camera.update();
        let view_projection = self.camera.view_projection();
        let effects = &self.effects;
        self.time += dt;
        self.uniforms.view_projection = view_projection.to_cols_array();
        self.uniforms.inverse_view_projection = view_projection.inverse().to_cols_array();
        self.uniforms.eye[..3].copy_from_slice(&self.camera.position().to_array());
        self.uniforms.surface[..2].copy_from_slice(&[effects.lightmap, effects.specular]);
        for crt in &mut self.uniforms.lights[1..] {
            crt.center[3] = effects.other_crts;
        }
        self.uniforms.fog = [
            effects.fog_density,
            effects.screen_beams,
            effects.particle_scatter,
            self.uniforms.fog[3] + dt * effects.fog_speed,
        ];
        let light = effects.light_enabled && effects.light_strength > 0.0;
        self.uniforms.volume = [
            effects.light_radius,
            if light { effects.light_strength } else { 0.0 },
            0.0,
            0.0,
        ];
        self.uniform_buffer.write(device, &[self.uniforms], 0);
        let mut encoder = device.gpu().create_command_encoder(&Default::default());
        if light {
            self.volume.clear(&mut encoder);
        }
        self.particles.step(
            device,
            &mut encoder,
            dt,
            view_projection,
            [self.hdr.width() as f32, self.hdr.height() as f32],
        )?;
        if light {
            self.volume.render(&mut encoder);
        }
        {
            let mut pass = self.hdr.begin_render_pass(
                &mut encoder,
                RenderPassOptions {
                    load_op: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    ..Default::default()
                },
            );
            self.group.bind(&mut pass, 0);
            self.draw.draw(&mut pass, &self.mesh, 1);
            self.particles.draw(&mut pass);
        }
        if effects.fog_enabled && effects.fog_density > 0.0 {
            self.fog.render(&mut encoder, &self.hdr);
        }
        self.post
            .render(device, &mut encoder, view, effects, self.time);
        device.queue().submit([encoder.finish()]);
        Ok(())
    }
}
