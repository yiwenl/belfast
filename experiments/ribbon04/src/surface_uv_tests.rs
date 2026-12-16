use super::{SceneUniform, HISTORY_LENGTH};
use crate::{materials::pattern_phase, simulation::seed_particles};
use belfast::{Buffer, BufferUsage, Compute, ComputeOptions, Device};
use bytemuck::Zeroable;
use glam::{Mat4, Vec3};

#[test]
#[ignore = "requires a native GPU adapter"]
fn surface_uv_stays_attached_across_wrap_length_and_camera_changes() {
    let device = pollster::block_on(Device::create_headless()).unwrap();
    let scope = device.gpu().push_error_scope(wgpu::ErrorFilter::Validation);
    let source = format!(
        "{}\n{}\n{}",
        belfast::WGSL_SHADOW_PCF_3X3,
        include_str!("trails.wgsl"),
        r#"
@group(1) @binding(2) var<storage, read_write> result: array<vec2<f32>>;

@compute @workgroup_size(5)
fn cs_main(@builtin(local_invocation_index) id: u32) {
    let segment = scene.counts.w - 2u - u32(scene.billboard.z);
    let offsets = array<u32, 5>(4u, 5u, 7u, 8u, 12u);
    result[id] = trail_vertex(segment * 8u + offsets[id], 0u).surface_uv;
}
"#,
    );
    let shader = Compute::new(&device, &source, ComputeOptions::new("RibbonSurfaceUvTest"));
    let uniform = Buffer::from_data(
        &device,
        &[SceneUniform::zeroed()],
        BufferUsage::uniform(),
        "TestSceneUniform",
    );
    let nodes: [[f32; 4]; HISTORY_LENGTH as usize] =
        std::array::from_fn(|slot| [slot as f32 * 0.0002, 0.0, 0.0, 0.0]);
    let storage = BufferUsage::storage();
    let history = Buffer::from_data(&device, &nodes, storage, "TestHistory");
    let seeds = Buffer::from_data(&device, &seed_particles()[..1], storage, "TestSeeds");
    let size = std::mem::size_of::<[[f32; 2]; 5]>() as u64;
    let result = Buffer::create(
        &device,
        size,
        storage | wgpu::BufferUsages::COPY_SRC,
        "TestUv",
    );
    let staging = Buffer::create(
        &device,
        size,
        wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        "TestUvReadback",
    );
    let groups = [&[&uniform][..], &[&history, &seeds, &result]].map(|buffers| {
        buffers
            .iter()
            .enumerate()
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: buffer.gpu().as_entire_binding(),
            })
            .collect::<Vec<_>>()
    });
    let groups = std::array::from_fn::<_, 2, _>(|index| {
        device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("TestUvBindings"),
            layout: &shader.get_bind_group_layout(index as u32),
            entries: &groups[index],
        })
    });
    let error = pollster::block_on(scope.pop());
    assert!(error.is_none(), "GPU pipeline validation failed: {error:?}");
    let scope = device.gpu().push_error_scope(wgpu::ErrorFilter::Validation);

    // At scale 3, the 192-sample mirror period does not divide the history ring.
    let scale = 3.0;
    let cases = [
        (799, 2, 410, 0.0),
        (800, 3, 800, 0.0),
        (801, 4, 410, 0.0),
        (801, 4, 410, 5.0),
        (959, 2, 410, 0.0),
        (960, 3, 800, 0.0),
        (961, 4, 410, 0.0),
        (192_000_000_801, 4, 800, 5.0),
    ];
    for (samples, node_age, visible, camera_x) in cases {
        let uniform_data = SceneUniform {
            counts: [
                1,
                HISTORY_LENGTH,
                (samples % u64::from(HISTORY_LENGTH)) as u32,
                visible,
            ],
            view_projection: Mat4::from_translation(Vec3::X * camera_x).to_cols_array(),
            billboard: [0.0, 0.0, node_age as f32, 0.0],
            materials: [1.0, scale, pattern_phase(samples, scale), 0.0],
            ..SceneUniform::zeroed()
        };
        uniform.write(&device, &[uniform_data], 0);
        let mut encoder = device.gpu().create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_bind_group(0, &groups[0], &[]);
            pass.set_bind_group(1, &groups[1], &[]);
            shader.dispatch(&mut pass, [1, 1, 1]);
        }
        encoder.copy_buffer_to_buffer(result.gpu(), 0, staging.gpu(), 0, size);
        device.queue().submit([encoder.finish()]);

        let (tx, rx) = std::sync::mpsc::channel();
        let slice = staging.gpu().slice(..);
        slice.map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
        device
            .gpu()
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        rx.recv().unwrap().unwrap();
        let uv: [[f32; 2]; 5] = bytemuck::pod_read_unaligned(&slice.get_mapped_range().unwrap());
        staging.gpu().unmap();

        let mirror = |value: f32| 1.0 - ((value * 0.5).rem_euclid(1.0) * 2.0 - 1.0).abs();
        let close = |actual: f32, expected: f32| {
            assert!(
                (actual - expected).abs() < 1e-5,
                "at sample {samples}, length {visible}, camera {camera_x}: {actual} != {expected}"
            );
        };
        close(uv[0][0], 0.0);
        close(uv[1][0], 2.0 / 3.0);
        close(uv[2][0], 2.0);
        close(mirror(uv[2][0]), mirror(uv[0][0]));
        let expected_phase = mirror(((samples - node_age) % 192) as f32 / 96.0);
        for endpoint in &uv[..4] {
            close(mirror(endpoint[1]), expected_phase);
        }
        close(uv[3][1], uv[0][1]);
        close(uv[4][1] - uv[3][1], 1.0 / 96.0);
    }
    let error = pollster::block_on(scope.pop());
    assert!(error.is_none(), "GPU validation failed: {error:?}");
}
