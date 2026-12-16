use belfast::{Device, DeviceOptions};
use belfast_experiment_ribbon04::scene::Scene;

#[test]
#[ignore = "requires a native GPU adapter"]
fn renders_particle_trails_and_recreates_targets_on_resize() {
    use belfast_experiment_ribbon04::post::PostSettings;
    let device = pollster::block_on(Device::create_headless_with_options(DeviceOptions {
        format: wgpu::TextureFormat::Rgba8Unorm,
        ..Default::default()
    }))
    .unwrap();
    let scope = device.gpu().push_error_scope(wgpu::ErrorFilter::Validation);
    let mut scene = Scene::new(&device).unwrap();
    scene
        .set_post_processing(PostSettings {
            grain_enabled: false,
            ..Default::default()
        })
        .unwrap();
    let mut outputs = Vec::new();

    for (resize, width) in [128, 64].into_iter().enumerate() {
        scene.camera.set_aspect(1.0).unwrap();
        scene.resize(&device, width, width);
        let before = render_pixels(&device, &mut scene, width, resize * 12, 0);
        let after = render_pixels(&device, &mut scene, width, resize * 12, 12);
        outputs.push((width, before, after));
    }

    let error = pollster::block_on(scope.pop());
    assert!(error.is_none(), "GPU validation failed: {error:?}");
    for (width, before, after) in outputs {
        assert!(
            before != after,
            "{width}px output must change as particle geometry advances; the background grade is static"
        );
        assert!(
            after.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255),
            "{width}px render must fill the output"
        );
    }
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn controls_change_static_trails_and_effects_without_rebuilding_the_scene() {
    use belfast_experiment_ribbon04::post::PostSettings;
    let device = pollster::block_on(Device::create_headless_with_options(DeviceOptions {
        format: wgpu::TextureFormat::Rgba8Unorm,
        ..Default::default()
    }))
    .unwrap();
    let scope = device.gpu().push_error_scope(wgpu::ErrorFilter::Validation);
    let mut scene = Scene::new(&device).unwrap();
    scene.resize(&device, 128, 128);
    let original_length = 100;
    scene.set_trail(original_length, 1.0).unwrap();
    let original = render_pixels(&device, &mut scene, 128, 0, 60);

    scene.set_trail(3, 1.0).unwrap();
    let short = render_pixels(&device, &mut scene, 128, 60, 0);
    assert_ne!(
        original, short,
        "Short trails must show only the newest history"
    );
    scene.set_trail(original_length, 1.0).unwrap();
    assert_eq!(
        original,
        render_pixels(&device, &mut scene, 128, 60, 0),
        "Restoring length preserves particle/history state"
    );
    scene.set_trail(original_length, 3.0).unwrap();
    assert_ne!(
        original,
        render_pixels(&device, &mut scene, 128, 60, 0),
        "Thickness must change the rendered tubes"
    );
    assert!(scene.set_trail(2, f32::NAN).is_err());
    scene.set_trail(original_length, 1.0).unwrap();

    let disabled = PostSettings {
        ao_enabled: false,
        dof_enabled: false,
        ..Default::default()
    };
    scene.set_post_processing(disabled).unwrap();
    let unfiltered = render_pixels(&device, &mut scene, 128, 60, 0);
    scene
        .set_post_processing(PostSettings {
            ao_intensity: 0.0,
            aperture: 0.0,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        unfiltered,
        render_pixels(&device, &mut scene, 128, 60, 0),
        "Zero strengths bypass both effects just like disabling them"
    );
    scene
        .set_post_processing(PostSettings {
            ao_enabled: true,
            ao_intensity: 3.0,
            ..disabled
        })
        .unwrap();
    assert_ne!(
        unfiltered,
        render_pixels(&device, &mut scene, 128, 60, 0),
        "SSAO strength must affect the image"
    );
    scene
        .set_post_processing(PostSettings {
            dof_enabled: true,
            auto_focus: false,
            focus: 0.1,
            aperture: 0.1,
            max_blur: 24.0,
            ..disabled
        })
        .unwrap();
    assert_ne!(
        unfiltered,
        render_pixels(&device, &mut scene, 128, 60, 0),
        "Manual focus and aperture must affect the image"
    );
    scene.set_post_processing(PostSettings::default()).unwrap();
    assert_eq!(
        original,
        render_pixels(&device, &mut scene, 128, 60, 0),
        "Restoring post defaults must restore the image"
    );
    let error = pollster::block_on(scope.pop());
    assert!(error.is_none(), "GPU validation failed: {error:?}");
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn material_ratio_recolors_existing_trails_without_resetting_them() {
    use belfast_experiment_ribbon04::post::PostSettings;
    let device = pollster::block_on(Device::create_headless_with_options(DeviceOptions {
        format: wgpu::TextureFormat::Rgba8Unorm,
        ..Default::default()
    }))
    .unwrap();
    let scope = device.gpu().push_error_scope(wgpu::ErrorFilter::Validation);
    let mut scene = Scene::new(&device).unwrap();
    scene.resize(&device, 256, 256);
    scene
        .set_post_processing(PostSettings {
            ao_enabled: false,
            dof_enabled: false,
            grain_enabled: false,
            ..Default::default()
        })
        .unwrap();
    scene.set_trail(410, 3.0).unwrap();
    let atlas: Vec<u8> = (0..1040 * 1040)
        .flat_map(|i| {
            if (i / 1040 / 8 + i % 1040 / 8) % 2 == 0 {
                [255, 0, 255, 255]
            } else {
                [0, 255, 0, 255]
            }
        })
        .collect();
    scene.set_pattern_atlas(&device, &atlas).unwrap();
    scene.set_trail_materials(0.0, 1.0).unwrap();
    let solid = render_pixels(&device, &mut scene, 256, 0, 90);
    scene.set_trail_materials(1.0, 1.0).unwrap();
    let pattern = render_pixels(&device, &mut scene, 256, 90, 0);
    scene.set_trail_materials(0.5, 1.0).unwrap();
    let mixed = render_pixels(&device, &mut scene, 256, 90, 0);
    assert_ne!(
        solid, pattern,
        "Atlas must replace solid trail colors at 100%"
    );
    assert_ne!(mixed, solid, "50% must include patterned trails");
    assert_ne!(mixed, pattern, "50% must retain solid trails");
    scene.set_trail_materials(0.0, 1.0).unwrap();
    assert_eq!(
        solid,
        render_pixels(&device, &mut scene, 256, 90, 0),
        "Restoring solid must preserve simulation and history"
    );
    scene.set_trail_materials(1.0, 0.25).unwrap();
    assert_ne!(
        pattern,
        render_pixels(&device, &mut scene, 256, 90, 0),
        "Pattern scale must change texture density"
    );
    let error = pollster::block_on(scope.pop());
    assert!(error.is_none(), "GPU validation failed: {error:?}");
}

fn render_pixels(
    device: &Device,
    scene: &mut Scene,
    width: u32,
    first_frame: usize,
    frames: usize,
) -> Vec<u8> {
    let size = wgpu::Extent3d {
        width,
        height: width,
        depth_or_array_layers: 1,
    };
    let texture = device.gpu().create_texture(&wgpu::TextureDescriptor {
        label: Some("Ribbon04TestOutput"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: device.format(),
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let bytes_per_row = width * 4;
    let readback = device.gpu().create_buffer(&wgpu::BufferDescriptor {
        label: Some("Ribbon04TestReadback"),
        size: u64::from(bytes_per_row * width),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let view = texture.create_view(&Default::default());
    scene.update(device, 0.0, first_frame as f64 * 1000.0 / 60.0);
    scene.render(device, &view).unwrap();
    for frame in first_frame..first_frame + frames {
        scene.update(device, 1.0 / 60.0, frame as f64 * 1000.0 / 60.0);
        scene.render(device, &view).unwrap();
    }
    let mut encoder = device.gpu().create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(width),
            },
        },
        size,
    );
    device.queue().submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
    device
        .gpu()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();
    let pixels = readback.slice(..).get_mapped_range().unwrap().to_vec();
    readback.unmap();
    pixels
}
