use belfast::{BindGroup, Buffer, BufferUsage, Device, Draw, DrawOptions, Mesh, MeshIndexFormat};

use crate::voxel_occlusion::VoxelOcclusion;

pub struct VoxelDebug {
    mesh: Mesh,
    draw: Draw,
    binding: BindGroup,
    cell_count: u32,
}

impl VoxelDebug {
    pub fn new(device: &Device, camera: &Buffer, voxel: &VoxelOcclusion) -> Result<Self, String> {
        let indices: [u16; 36] = [
            0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4,
            6, 1, 3, 5, 3, 7, 5,
        ];
        let mut mesh = Mesh::new(8).map_err(|error| error.to_string())?;
        mesh.set_index_buffer(
            Buffer::from_data(device, &indices, BufferUsage::index(), "VoxelDebugIndices"),
            indices.len() as u32,
            MeshIndexFormat::Uint16,
        )
        .map_err(|error| error.to_string())?;
        let mut options = DrawOptions::new("VoxelDensityDebug", device.format());
        options.targets[0].as_mut().unwrap().blend = None;
        options.depth_stencil = Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        });
        let draw = Draw::new(device, include_str!("voxel-debug.wgsl"), &mesh, options);
        let binding = BindGroup::create(
            device,
            &draw.get_bind_group_layout(0),
            &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera.gpu().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: voxel.params().gpu().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: voxel.density().gpu().as_entire_binding(),
                },
            ],
            "VoxelDensityDebugBinding",
        );
        Ok(Self {
            mesh,
            draw,
            binding,
            cell_count: voxel.cell_count(),
        })
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        self.binding.bind(pass, 0);
        self.draw.draw(pass, &self.mesh, self.cell_count);
    }
}
