use bytemuck::{Pod, Zeroable};
use image::RgbaImage;

const AUDITORIUM: &str = "MAT_Auditorium_Floor";
const STAGE: &str = "MAT_Stage_Floor";

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub light_uv: [f32; 2],
    pub kind: u32,
    pub reflectance: f32,
}

pub struct Floor {
    pub albedo: RgbaImage,
    pub normal: RgbaImage,
    pub roughness: RgbaImage,
    pub normal_scale: f32,
}

pub struct Model {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub floors: [Floor; 2],
}

impl Model {
    pub fn load(glb: &[u8]) -> Result<Self, String> {
        let gltf = gltf::Gltf::from_slice(glb).map_err(|e| format!("Theater GLB: {e}"))?;
        let blob = gltf.blob.as_deref().ok_or("Missing theater GLB buffer")?;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        // build_scene.py exports each mesh once, already in world space.
        for primitive in gltf.meshes().flat_map(|mesh| mesh.primitives()) {
            // M1 stores the procedural materials' albedo in the static lightmap only.
            // Use their nominal build_scene.py values for light from moving particles.
            let (kind, reflectance) = match primitive.material().name() {
                Some(AUDITORIUM) => (1, 1.0),
                Some(STAGE) => (2, 1.0),
                Some("MAT_CRT_Glass_Dark") => (3, 0.045),
                Some("MAT_CRT_Screen_Lit") => (4, 1.0),
                Some("MAT_CRT_Screen_Hero") => (5, 1.0),
                Some("MAT_Theater_Plaster") => (0, 0.32),
                Some("MAT_Theater_Ornament") => (0, 0.42),
                Some("MAT_Stage_Apron") => (0, 0.19),
                Some("MAT_Backstage_Brick") => (0, 0.11),
                Some("MAT_Rubble") => (0, 0.30),
                Some("MAT_CRT_Cabinet") => (0, 0.10),
                Some("MAT_CRT_Trim") => (0, 0.18),
                Some("MAT_Cable") => (0, 0.035),
                _ => (0, 0.14),
            };
            let reader = primitive.reader(|_| Some(blob));
            let positions = reader.read_positions().ok_or("Missing positions")?;
            let normals = reader.read_normals().ok_or("Missing normals")?;
            let uv = reader.read_tex_coords(0).ok_or("Missing UVs")?.into_f32();
            let light_uv = reader
                .read_tex_coords(1)
                .ok_or("Missing lightmap UVs")?
                .into_f32();
            let count = positions.len();
            if normals.len() != count || uv.len() != count || light_uv.len() != count {
                return Err("Mismatched theater vertex attributes".into());
            }

            let base = vertices.len() as u32;
            for ((position, normal), (uv, light_uv)) in positions.zip(normals).zip(uv.zip(light_uv))
            {
                vertices.push(Vertex {
                    position,
                    normal,
                    uv,
                    light_uv,
                    kind,
                    reflectance,
                });
            }
            for index in reader.read_indices().ok_or("Missing indices")?.into_u32() {
                if index as usize >= count {
                    return Err("Theater mesh index out of bounds".into());
                }
                indices.push(base + index);
            }
        }

        let floor = |name: &str| -> Result<Floor, String> {
            let material = gltf
                .materials()
                .find(|m| m.name() == Some(name))
                .ok_or_else(|| format!("Missing {name}"))?;
            let pbr = material.pbr_metallic_roughness();
            let albedo = pbr.base_color_texture().ok_or("Missing floor albedo")?;
            let normal = material.normal_texture().ok_or("Missing floor normal")?;
            let roughness = pbr
                .metallic_roughness_texture()
                .ok_or("Missing floor roughness")?;
            Ok(Floor {
                albedo: decode(albedo.texture(), blob)?,
                normal: decode(normal.texture(), blob)?,
                roughness: decode(roughness.texture(), blob)?,
                normal_scale: normal.scale(),
            })
        };
        Ok(Self {
            vertices,
            indices,
            floors: [floor(AUDITORIUM)?, floor(STAGE)?],
        })
    }
}

fn decode(texture: gltf::Texture<'_>, blob: &[u8]) -> Result<RgbaImage, String> {
    let gltf::image::Source::View { view, .. } = texture.source().source() else {
        return Err("Floor textures must be embedded in the GLB".into());
    };
    let png = blob
        .get(view.offset()..)
        .and_then(|bytes| bytes.get(..view.length()))
        .ok_or("Truncated floor texture")?;
    image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map(|image| image.into_rgba8())
        .map_err(|e| format!("Floor PNG: {e}"))
}
