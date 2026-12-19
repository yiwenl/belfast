"""Build the Abandoned Theater + staggered CRT tower Blender scene and Belfast exports.

Run headless (never touches an open GUI file):
  /Applications/Blender.app/Contents/MacOS/Blender --background --factory-startup \
    --python experiments/abandoned_theater/tools/build_scene.py
"""
from __future__ import annotations

import json
import math
import random
import struct
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector, noise

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "assets"
TEX_DIR = ASSETS / "textures"
PUBLIC = ROOT / "public"
ASSETS.mkdir(parents=True, exist_ok=True)
TEX_DIR.mkdir(parents=True, exist_ok=True)
PUBLIC.mkdir(parents=True, exist_ok=True)

STAGE_Z = 1.05
STAGE_FRONT_Y = 0.0
STAGE_BACK_Y = 8.6
AUD_BACK_Y = -13.2
HALL_HALF_W = 7.6
PROSC_HALF_W = 5.15
PROSC_SPRING_Z = 5.65
PROSC_CROWN_Z = 7.75
CEIL_Z = 8.95


def clear_scene() -> None:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    if scene.world is None:
        scene.world = bpy.data.worlds.new("World")


def make_collection(name: str, parent=None):
    col = bpy.data.collections.new(name)
    (parent or bpy.context.scene.collection).children.link(col)
    return col


def link_obj(obj, col):
    for c in list(obj.users_collection):
        c.objects.unlink(obj)
    col.objects.link(obj)
    return obj


def set_box_uvs(bm: bmesh.types.BMesh, scale: float = 0.25) -> None:
    uv_layer = bm.loops.layers.uv.verify()
    for face in bm.faces:
        n = face.normal
        ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
        for loop in face.loops:
            v = loop.vert.co
            if az >= ax and az >= ay:
                uv = (v.x * scale, v.y * scale)
            elif ax >= ay:
                uv = (v.y * scale, v.z * scale)
            else:
                uv = (v.x * scale, v.z * scale)
            loop[uv_layer].uv = uv


def finalize_mesh(
    name: str,
    bm: bmesh.types.BMesh,
    mat,
    col,
    smooth: bool = False,
    uv_scale: float = 0.25,
    displace_amp: float = 0.0,
    displace_freq: float = 0.7,
):
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    if displace_amp > 0.0:
        for v in bm.verts:
            n = noise.noise(v.co * displace_freq)
            v.co += v.normal * (n * displace_amp)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    set_box_uvs(bm, scale=uv_scale)
    mesh = bpy.data.meshes.new(name + "Mesh")
    bm.to_mesh(mesh)
    bm.free()
    if smooth:
        for p in mesh.polygons:
            p.use_smooth = True
    mesh.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh)
    link_obj(obj, col)
    return obj


def add_box(bm: bmesh.types.BMesh, center, size, rot=None, subd: int = 0):
    mat = Matrix.Translation(Vector(center))
    if rot is not None:
        mat = mat @ rot.to_matrix().to_4x4()
    mat = mat @ Matrix.Diagonal((size[0], size[1], size[2], 1.0))
    ret = bmesh.ops.create_cube(bm, size=1.0, matrix=mat)
    verts = ret["verts"]
    if subd > 0:
        edges = list({e for v in verts for e in v.link_edges})
        bmesh.ops.subdivide_edges(bm, edges=edges, cuts=subd, use_grid_fill=True)
    return verts


def create_monochrome_material(
    name: str,
    base_val: float,
    roughness: float = 0.85,
    metallic: float = 0.0,
    noise_scale: float = 4.5,
    noise_contrast: float = 0.35,
    bump_strength: float = 0.28,
    emission: float = 0.0,
    emission_color=(1.0, 1.0, 1.0),
    coat: float = 0.0,
):
    mat = bpy.data.materials.new(name)
    if not mat.use_nodes:
        mat.use_nodes = True
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    bsdf = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
    # Default value stays white so glTF fallback baseColorFactor is [1,1,1,1] when multiplying by baked lightmap.
    bsdf.inputs["Base Color"].default_value = (1.0, 1.0, 1.0, 1.0)
    bsdf.inputs["Metallic"].default_value = metallic
    bsdf.inputs["Roughness"].default_value = roughness
    if coat > 0.0 and "Coat Weight" in bsdf.inputs:
        bsdf.inputs["Coat Weight"].default_value = coat
        bsdf.inputs["Coat Roughness"].default_value = 0.08

    if emission > 0.0:
        bsdf.inputs["Base Color"].default_value = (*emission_color, 1.0)
        if "Emission Color" in bsdf.inputs:
            bsdf.inputs["Emission Color"].default_value = (*emission_color, 1.0)
        if "Emission Strength" in bsdf.inputs:
            bsdf.inputs["Emission Strength"].default_value = emission
        return mat

    # Slight warm silver-gelatin archival tint baked into monochrome albedo
    warm = (1.0, 0.992, 0.978)
    tex_coord = nodes.new("ShaderNodeTexCoord")
    noise_a = nodes.new("ShaderNodeTexNoise")
    noise_a.inputs["Scale"].default_value = noise_scale
    noise_a.inputs["Detail"].default_value = 8.0
    noise_a.inputs["Roughness"].default_value = 0.68
    links.new(tex_coord.outputs["Object"], noise_a.inputs["Vector"])

    noise_b = nodes.new("ShaderNodeTexNoise")
    noise_b.inputs["Scale"].default_value = noise_scale * 4.5
    noise_b.inputs["Detail"].default_value = 6.0
    links.new(tex_coord.outputs["Object"], noise_b.inputs["Vector"])

    mix_n = nodes.new("ShaderNodeMix")
    mix_n.data_type = "FLOAT"
    mix_n.inputs["Factor"].default_value = 0.35
    links.new(noise_a.outputs["Fac"], mix_n.inputs["A"])
    links.new(noise_b.outputs["Fac"], mix_n.inputs["B"])

    ramp = nodes.new("ShaderNodeValToRGB")
    lo = max(0.008, base_val * (1.0 - noise_contrast))
    hi = min(0.92, base_val * (1.0 + noise_contrast))
    ramp.color_ramp.elements[0].position = 0.25
    ramp.color_ramp.elements[0].color = (lo * warm[0], lo * warm[1], lo * warm[2], 1.0)
    ramp.color_ramp.elements[1].position = 0.78
    ramp.color_ramp.elements[1].color = (hi * warm[0], hi * warm[1], hi * warm[2], 1.0)
    links.new(mix_n.outputs["Result"], ramp.inputs["Fac"])
    links.new(ramp.outputs["Color"], bsdf.inputs["Base Color"])

    if bump_strength > 0.0:
        bump = nodes.new("ShaderNodeBump")
        bump.inputs["Strength"].default_value = bump_strength
        bump.inputs["Distance"].default_value = 0.04
        links.new(mix_n.outputs["Result"], bump.inputs["Height"])
        links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])

    # Vary roughness slightly with decay noise for realistic plaster/wood highlights
    r_map = nodes.new("ShaderNodeMapRange")
    r_map.inputs["From Min"].default_value = 0.2
    r_map.inputs["From Max"].default_value = 0.8
    r_map.inputs["To Min"].default_value = max(0.08, roughness - 0.14)
    r_map.inputs["To Max"].default_value = min(0.98, roughness + 0.1)
    links.new(mix_n.outputs["Result"], r_map.inputs["Value"])
    links.new(r_map.outputs["Result"], bsdf.inputs["Roughness"])
    return mat


def _tileable_value_noise(res: int, period_x: int, period_y: int, rng: np.random.Generator) -> np.ndarray:
    """Seamless periodic 2D value noise on [0, 1], shape (res, res) with axis 0 = V (bottom-up), axis 1 = U."""
    grid = rng.random((period_y, period_x), dtype=np.float32)
    u = np.linspace(0.0, period_x, res, endpoint=False, dtype=np.float32)
    v = np.linspace(0.0, period_y, res, endpoint=False, dtype=np.float32)
    ix0 = np.floor(u).astype(np.int32)
    iy0 = np.floor(v).astype(np.int32)
    ix1 = (ix0 + 1) % period_x
    iy1 = (iy0 + 1) % period_y
    fx = u - ix0
    fy = v - iy0
    sx = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0)
    sy = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0)
    c00 = grid[iy0[:, None], ix0[None, :]]
    c10 = grid[iy0[:, None], ix1[None, :]]
    c01 = grid[iy1[:, None], ix0[None, :]]
    c11 = grid[iy1[:, None], ix1[None, :]]
    a = c00 * (1.0 - sx[None, :]) + c10 * sx[None, :]
    b = c01 * (1.0 - sx[None, :]) + c11 * sx[None, :]
    return a * (1.0 - sy[:, None]) + b * sy[:, None]


def _tileable_fbm(res: int, base_px: int, base_py: int, octaves: int, rng: np.random.Generator, persistence: float = 0.52) -> np.ndarray:
    acc = np.zeros((res, res), dtype=np.float32)
    amp = 1.0
    norm = 0.0
    for k in range(octaves):
        px = min(res // 2, base_px * (1 << k))
        py = min(res // 2, base_py * (1 << k))
        acc += _tileable_value_noise(res, max(2, px), max(2, py), rng) * amp
        norm += amp
        amp *= persistence
    return acc / norm


def _tileable_voronoi_cracks(res: int, cells: int, warp_u: np.ndarray, warp_v: np.ndarray, rng: np.random.Generator) -> np.ndarray:
    """Return distance-to-nearest-edge (d2 - d1) on a seamless periodic Voronoi diagram."""
    pts_x = (np.arange(cells)[None, :] + rng.uniform(0.12, 0.88, (cells, cells))).ravel() / cells
    pts_y = (np.arange(cells)[:, None] + rng.uniform(0.12, 0.88, (cells, cells))).ravel() / cells
    u = (np.linspace(0.0, 1.0, res, endpoint=False, dtype=np.float32)[None, :] + warp_u) % 1.0
    v = (np.linspace(0.0, 1.0, res, endpoint=False, dtype=np.float32)[:, None] + warp_v) % 1.0
    d1 = np.full((res, res), 1e9, dtype=np.float32)
    d2 = np.full((res, res), 1e9, dtype=np.float32)
    for px, py in zip(pts_x, pts_y):
        dx = np.abs(u - px)
        dx = np.minimum(dx, 1.0 - dx)
        dy = np.abs(v - py)
        dy = np.minimum(dy, 1.0 - dy)
        dist = np.sqrt(dx * dx + dy * dy)
        mask1 = dist < d1
        d2 = np.where(mask1, d1, np.minimum(d2, dist))
        d1 = np.where(mask1, dist, d1)
    return (d2 - d1) * cells


def _height_to_normal(height: np.ndarray, strength: float) -> np.ndarray:
    """Convert seamless 2D height [0, 1] into OpenGL (+Y) tangent-space normal RGB [0, 1]."""
    # Sobel-weighted periodic gradients for crisp bevels without aliasing
    h = height.astype(np.float32)
    dh_du = (
        (np.roll(h, -1, axis=1) - np.roll(h, 1, axis=1)) * 2.0
        + (np.roll(np.roll(h, -1, axis=1), -1, axis=0) - np.roll(np.roll(h, 1, axis=1), -1, axis=0))
        + (np.roll(np.roll(h, -1, axis=1), 1, axis=0) - np.roll(np.roll(h, 1, axis=1), 1, axis=0))
    ) * (strength * 0.125)
    dh_dv = (
        (np.roll(h, -1, axis=0) - np.roll(h, 1, axis=0)) * 2.0
        + (np.roll(np.roll(h, -1, axis=0), -1, axis=1) - np.roll(np.roll(h, 1, axis=0), -1, axis=1))
        + (np.roll(np.roll(h, -1, axis=0), 1, axis=1) - np.roll(np.roll(h, 1, axis=0), 1, axis=1))
    ) * (strength * 0.125)
    nx = -dh_du
    ny = -dh_dv
    nz = np.ones_like(h)
    inv_len = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz)
    rgb = np.stack([nx * inv_len * 0.5 + 0.5, ny * inv_len * 0.5 + 0.5, nz * inv_len * 0.5 + 0.5], axis=-1)
    return np.clip(rgb, 0.0, 1.0)


def _save_png_image(name: str, rgb_or_gray: np.ndarray, filepath: Path, non_color: bool = False):
    h, w = rgb_or_gray.shape[:2]
    if rgb_or_gray.ndim == 2:
        g = np.clip(rgb_or_gray, 0.0, 1.0).astype(np.float32)
        rgba = np.stack([g, g, g, np.ones_like(g)], axis=-1)
    else:
        rgb = np.clip(rgb_or_gray, 0.0, 1.0).astype(np.float32)
        rgba = np.concatenate([rgb, np.ones((h, w, 1), dtype=np.float32)], axis=-1)
    img = bpy.data.images.new(name, width=w, height=h, alpha=False, float_buffer=False)
    # Set colorspace BEFORE writing pixels: Blender 5.3 resets unsaved pixel buffers on colorspace change.
    img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    img.pixels.foreach_set(np.ascontiguousarray(rgba, dtype=np.float32).ravel())
    img.update()
    img.filepath_raw = str(filepath)
    img.file_format = "PNG"
    img.save()
    img.pack()
    sample = np.empty(h * w * 4, dtype=np.float32)
    img.pixels.foreach_get(sample)
    assert float(sample[0::4].std()) > 1e-4, f"Saved image {name} appears flat/blank"
    return img


def generate_floor_textures(res: int = 1024) -> dict[str, dict[str, bpy.types.Image]]:
    """Synthesize seamless 1024x1024 albedo, roughness, normal, and displacement PNGs for both floors."""
    rng = np.random.default_rng(201502)
    u = np.linspace(0.0, 1.0, res, endpoint=False, dtype=np.float32)[None, :]
    v = np.linspace(0.0, 1.0, res, endpoint=False, dtype=np.float32)[:, None]

    # --- 1. Stage weathered floorboards (12 planks across V, staggered butt joints along U) ---
    n_planks = 12
    plank_f = v * n_planks
    plank_idx = np.floor(plank_f).astype(np.int32) % n_planks
    local_v = plank_f - np.floor(plank_f)

    # Staggered butt joints (2 joints per plank row)
    joint_offsets = rng.uniform(0.0, 0.5, n_planks).astype(np.float32)
    joint_u = ((u * 2.0) + joint_offsets[plank_idx]) % 1.0
    board_id = (plank_idx * 2 + np.floor((u * 2.0) + joint_offsets[plank_idx]).astype(np.int32) % 2)
    n_boards = n_planks * 2

    # Slight organic edge wobble along seams; keep butt-joints hairline-sharp like real tongue-and-groove timber
    edge_wobble = (_tileable_fbm(res, 16, 16, 3, rng) - 0.5) * 0.032
    dist_v_seam = np.minimum(local_v, 1.0 - local_v) + edge_wobble * 0.30
    dist_u_seam = np.minimum(joint_u, 1.0 - joint_u) * 0.5 + edge_wobble * 0.06
    v_groove = np.clip((dist_v_seam - 0.012) / 0.040, 0.0, 1.0)
    u_groove = np.clip((dist_u_seam - 0.0022) / 0.0095, 0.0, 1.0)
    seam_mask = np.minimum(v_groove, 0.25 + 0.75 * u_groove)
    seam_mask = seam_mask * seam_mask * (3.0 - 2.0 * seam_mask)

    # Individual board height step + dried cross-grain cupping + subtle bow
    board_h = rng.uniform(-0.12, 0.12, n_boards).astype(np.float32)[board_id]
    board_tone = rng.uniform(-0.07, 0.07, n_boards).astype(np.float32)[board_id]
    cupping = -0.10 * (2.0 * local_v - 1.0) ** 2 + 0.035

    # Anisotropic longitudinal wood grain & ring contours + fine splinters
    grain_warp = _tileable_fbm(res, 4, 24, 4, rng)
    grain_coarse = np.sin((local_v * 5.0 + grain_warp * 3.8 + board_id * 0.7) * math.tau) * 0.5 + 0.5
    grain_fibers = _tileable_fbm(res, 8, 96, 4, rng, persistence=0.58)
    grain_micro = _tileable_fbm(res, 32, 256, 3, rng, persistence=0.55)
    dust_patch = _tileable_fbm(res, 4, 4, 4, rng)
    dust_mask = np.clip((dust_patch - 0.50) * 2.2, 0.0, 1.0)

    # Countersunk nail-head dimples near butt joints
    nail_u = np.minimum(np.abs(joint_u - 0.035), np.abs(joint_u - 0.965))
    nail_v = np.minimum(np.abs(local_v - 0.24), np.abs(local_v - 0.76))
    nail_r = np.sqrt((nail_u * 2.0) ** 2 + (nail_v / n_planks * 2.0) ** 2)
    nail_dimple = np.clip((nail_r - 0.004) / 0.006, 0.0, 1.0)

    # Macro displacement height (planks, cupping, grooves, slight warping)
    stage_disp = 0.54 + board_h + cupping + (grain_coarse - 0.5) * 0.06 + (grain_fibers - 0.5) * 0.08
    stage_disp = stage_disp * (0.28 + 0.72 * seam_mask) * (0.88 + 0.12 * nail_dimple)
    stage_disp = np.clip(stage_disp, 0.0, 1.0)

    # Full micro-relief height for normal map
    stage_micro = np.clip(stage_disp + (grain_micro - 0.5) * 0.14 - dust_mask * 0.03, 0.0, 1.0)
    stage_normal = _height_to_normal(stage_micro, strength=14.0)

    # Warm silver-gelatin monochrome albedo & roughness (dust fills crevices and dulls specular)
    stage_luma = 0.24 + board_tone + (grain_coarse - 0.5) * 0.06 + (grain_fibers - 0.5) * 0.08
    stage_luma = stage_luma * (0.35 + 0.65 * seam_mask) + dust_mask * 0.13 + (1.0 - seam_mask) * dust_mask * 0.08
    stage_luma = np.clip(stage_luma, 0.03, 0.78)
    stage_albedo = np.stack([stage_luma, stage_luma * 0.992, stage_luma * 0.978], axis=-1)
    stage_rough = np.clip(0.58 + (1.0 - seam_mask) * 0.34 + dust_mask * 0.28 + (1.0 - grain_fibers) * 0.12, 0.42, 0.98)

    # --- 2. Auditorium weathered concrete / peeled theater floor (sparse hairline fractures + spalling + damp/dust contrast) ---
    n_slabs = 2
    warp_u = (_tileable_fbm(res, 6, 6, 4, rng) - 0.5) * 0.06
    warp_v = (_tileable_fbm(res, 6, 6, 4, rng) - 0.5) * 0.06

    # Subtle weathered concrete slab expansion joints (thin, worn, not deep trenches)
    su = ((u * n_slabs) + warp_u * 0.16) % 1.0
    sv = ((v * n_slabs) + warp_v * 0.16) % 1.0
    slab_d = np.minimum(np.minimum(su, 1.0 - su), np.minimum(sv, 1.0 - sv))
    slab_groove = np.clip((slab_d - 0.0018) / 0.0085, 0.0, 1.0)
    slab_groove = slab_groove * slab_groove * (3.0 - 2.0 * slab_groove)
    slab_id = (np.floor(u * n_slabs).astype(np.int32) % n_slabs) + n_slabs * (np.floor(v * n_slabs).astype(np.int32) % n_slabs)
    slab_tilt = rng.uniform(-0.045, 0.045, n_slabs * n_slabs).astype(np.float32)[slab_id]

    # Localized sparse hairline cracks (masked so only stressed zones fracture, avoiding mud-crack spiderwebs)
    cracks_big = _tileable_voronoi_cracks(res, 4, warp_u * 1.5, warp_v * 1.5, rng)
    cracks_fine = _tileable_voronoi_cracks(res, 9, warp_u * 1.1, warp_v * 1.1, rng)
    fracture_zone = np.clip((_tileable_fbm(res, 2, 2, 3, rng) - 0.46) * 3.8, 0.0, 1.0)
    raw_big = 1.0 - np.clip((cracks_big - 0.003) / 0.014, 0.0, 1.0)
    raw_fine = 1.0 - np.clip((cracks_fine - 0.002) / 0.010, 0.0, 1.0)
    crack_depth = np.clip(raw_big * (0.25 + 0.75 * fracture_zone) + raw_fine * 0.45 * fracture_zone, 0.0, 1.0)
    crack_mask = 1.0 - crack_depth

    # Spalled / peeled concrete screed patches exposing rough aggregate pits beneath smoother worn concrete
    macro_noise = _tileable_fbm(res, 4, 4, 5, rng)
    mid_noise = _tileable_fbm(res, 16, 16, 4, rng)
    grit_noise = _tileable_fbm(res, 64, 64, 4, rng, persistence=0.62)
    fine_sand = _tileable_fbm(res, 128, 128, 3, rng, persistence=0.58)
    spall = np.clip((macro_noise - 0.54) / 0.09, 0.0, 1.0)
    spall = spall * spall * (3.0 - 2.0 * spall)
    # Powdery plaster dust drifts vs. smooth worn/damp concrete patches (Sugimoto Franklin Park feel)
    dust_conc = np.clip((_tileable_fbm(res, 4, 4, 4, rng) - 0.44) * 2.2, 0.0, 1.0)
    damp_sheen = np.clip((0.46 - _tileable_fbm(res, 2, 2, 4, rng)) * 2.6, 0.0, 1.0) * (1.0 - spall) * (1.0 - dust_conc)

    aud_disp = 0.56 + slab_tilt + (macro_noise - 0.5) * 0.18 - spall * 0.22 + (mid_noise - 0.5) * 0.12
    aud_disp = aud_disp - (1.0 - slab_groove) * 0.18 - crack_depth * 0.26 + dust_conc * 0.06
    aud_disp = np.clip(aud_disp, 0.0, 1.0)

    aud_micro = np.clip(
        aud_disp + (grit_noise - 0.5) * (0.08 + 0.22 * spall) + (fine_sand - 0.5) * (0.05 + 0.10 * dust_conc),
        0.0,
        1.0,
    )
    aud_normal = _height_to_normal(aud_micro, strength=15.0)

    aud_luma = 0.26 + slab_tilt * 0.4 + (macro_noise - 0.5) * 0.16 - spall * 0.08 + (mid_noise - 0.5) * 0.08
    aud_luma = aud_luma * (0.48 + 0.52 * crack_mask) * (0.68 + 0.32 * slab_groove) + dust_conc * 0.16 - damp_sheen * 0.07
    aud_luma = np.clip(aud_luma, 0.03, 0.80)
    aud_albedo = np.stack([aud_luma, aud_luma * 0.992, aud_luma * 0.980], axis=-1)
    aud_rough = np.clip(
        0.64 + spall * 0.28 + dust_conc * 0.26 + crack_depth * 0.25 - damp_sheen * 0.36 + (grit_noise - 0.5) * 0.12,
        0.24,
        0.98,
    )

    return {
        "stage": {
            "albedo": _save_png_image("StageWood_Albedo", stage_albedo, TEX_DIR / "stage_wood_albedo.png", non_color=False),
            "roughness": _save_png_image("StageWood_Roughness", stage_rough, TEX_DIR / "stage_wood_roughness.png", non_color=True),
            "normal": _save_png_image("StageWood_Normal", stage_normal, TEX_DIR / "stage_wood_normal.png", non_color=True),
            "disp": _save_png_image("StageWood_Disp", stage_disp, TEX_DIR / "stage_wood_disp.png", non_color=True),
        },
        "auditorium": {
            "albedo": _save_png_image("AuditoriumFloor_Albedo", aud_albedo, TEX_DIR / "auditorium_floor_albedo.png", non_color=False),
            "roughness": _save_png_image("AuditoriumFloor_Roughness", aud_rough, TEX_DIR / "auditorium_floor_roughness.png", non_color=True),
            "normal": _save_png_image("AuditoriumFloor_Normal", aud_normal, TEX_DIR / "auditorium_floor_normal.png", non_color=True),
            "disp": _save_png_image("AuditoriumFloor_Disp", aud_disp, TEX_DIR / "auditorium_floor_disp.png", non_color=True),
        },
    }


def create_textured_floor_material(name: str, tex_set: dict[str, bpy.types.Image], normal_strength: float = 1.25):
    """PBR material driven by real PNG albedo, roughness, and tangent-space normal maps (exports cleanly to GLB)."""
    mat = bpy.data.materials.new(name)
    if not mat.use_nodes:
        mat.use_nodes = True
    nt = mat.node_tree
    nodes = nt.nodes
    links = nt.links
    bsdf = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Metallic"].default_value = 0.0

    n_uv = nodes.new("ShaderNodeUVMap")
    n_uv.uv_map = "UVMap"

    n_albedo = nodes.new("ShaderNodeTexImage")
    n_albedo.image = tex_set["albedo"]
    links.new(n_uv.outputs["UV"], n_albedo.inputs["Vector"])
    links.new(n_albedo.outputs["Color"], bsdf.inputs["Base Color"])

    n_rough = nodes.new("ShaderNodeTexImage")
    n_rough.image = tex_set["roughness"]
    links.new(n_uv.outputs["UV"], n_rough.inputs["Vector"])
    links.new(n_rough.outputs["Color"], bsdf.inputs["Roughness"])

    n_norm_tex = nodes.new("ShaderNodeTexImage")
    n_norm_tex.image = tex_set["normal"]
    links.new(n_uv.outputs["UV"], n_norm_tex.inputs["Vector"])
    n_norm_map = nodes.new("ShaderNodeNormalMap")
    n_norm_map.inputs["Strength"].default_value = normal_strength
    links.new(n_norm_tex.outputs["Color"], n_norm_map.inputs["Color"])
    links.new(n_norm_map.outputs["Normal"], bsdf.inputs["Normal"])
    return mat


def build_displaced_floor(
    name: str,
    x_min: float,
    x_max: float,
    y_min: float,
    y_max: float,
    z_top: float,
    seg_x: int,
    seg_y: int,
    tile_m: float,
    mat: bpy.types.Material,
    disp_image: bpy.types.Image,
    disp_strength: float,
    col,
):
    """Create a finely subdivided top floor plane with planar tiled UVs and a UV-driven Displace modifier."""
    bm = bmesh.new()
    grid = []
    for iy in range(seg_y + 1):
        y = y_min + (y_max - y_min) * (iy / seg_y)
        row = []
        for ix in range(seg_x + 1):
            x = x_min + (x_max - x_min) * (ix / seg_x)
            row.append(bm.verts.new((x, y, z_top)))
        grid.append(row)
    uv_layer = bm.loops.layers.uv.verify()
    for iy in range(seg_y):
        for ix in range(seg_x):
            f = bm.faces.new((grid[iy][ix], grid[iy][ix + 1], grid[iy + 1][ix + 1], grid[iy + 1][ix]))
            for loop in f.loops:
                co = loop.vert.co
                loop[uv_layer].uv = ((co.x - x_min) / tile_m, (co.y - y_min) / tile_m)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new(name + "Mesh")
    bm.to_mesh(mesh)
    bm.free()
    for p in mesh.polygons:
        p.use_smooth = True
    mesh.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh)
    link_obj(obj, col)

    tex = bpy.data.textures.new(f"TEX_{name}_Disp", type="IMAGE")
    tex.image = disp_image
    tex.extension = "REPEAT"
    mod = obj.modifiers.new(name="FloorDisplace", type="DISPLACE")
    mod.texture = tex
    mod.texture_coords = "UV"
    mod.direction = "Z"
    mod.mid_level = 0.5
    mod.strength = disp_strength
    return obj


def build_materials(floor_tex: dict[str, dict[str, bpy.types.Image]]) -> dict[str, bpy.types.Material]:
    return {
        "plaster": create_monochrome_material(
            "MAT_Theater_Plaster", 0.32, roughness=0.88, noise_scale=1.1, noise_contrast=0.52, bump_strength=0.45
        ),
        "ornament": create_monochrome_material(
            "MAT_Theater_Ornament", 0.42, roughness=0.82, noise_scale=2.4, noise_contrast=0.42, bump_strength=0.38
        ),
        "floor": create_textured_floor_material("MAT_Auditorium_Floor", floor_tex["auditorium"], normal_strength=1.35),
        "stage_floor": create_textured_floor_material("MAT_Stage_Floor", floor_tex["stage"], normal_strength=1.30),
        "stage_wood": create_monochrome_material(
            "MAT_Stage_Apron", 0.19, roughness=0.76, noise_scale=3.0, noise_contrast=0.38, bump_strength=0.3
        ),
        "backstage": create_monochrome_material(
            "MAT_Backstage_Brick", 0.11, roughness=0.92, noise_scale=1.8, noise_contrast=0.4, bump_strength=0.42
        ),
        "rubble": create_monochrome_material(
            "MAT_Rubble", 0.30, roughness=0.92, noise_scale=3.5, noise_contrast=0.48, bump_strength=0.48
        ),
        "crt_body": create_monochrome_material(
            "MAT_CRT_Cabinet", 0.10, roughness=0.58, metallic=0.18, noise_scale=6.0, noise_contrast=0.28, bump_strength=0.14
        ),
        "crt_trim": create_monochrome_material(
            "MAT_CRT_Trim", 0.18, roughness=0.45, metallic=0.35, noise_scale=9.0, noise_contrast=0.2, bump_strength=0.08
        ),
        "crt_dark": create_monochrome_material(
            "MAT_CRT_Glass_Dark", 0.045, roughness=0.16, metallic=0.05, noise_scale=8.0, noise_contrast=0.15, bump_strength=0.02, coat=0.75
        ),
        "crt_lit": create_monochrome_material(
            "MAT_CRT_Screen_Lit", 1.0, roughness=0.15, emission=18.0, emission_color=(0.98, 0.99, 1.0)
        ),
        "crt_hero": create_monochrome_material(
            "MAT_CRT_Screen_Hero", 1.0, roughness=0.15, emission=24.0, emission_color=(1.0, 0.985, 0.96)
        ),
        "cable": create_monochrome_material(
            "MAT_Cable", 0.035, roughness=0.65, noise_scale=12.0, noise_contrast=0.1, bump_strength=0.05
        ),
    }


def add_arch_voussoirs(
    bm: bmesh.types.BMesh,
    y_center: float,
    depth: float,
    rx_inner: float,
    rz_inner: float,
    spring_z: float,
    thickness: float,
    segments: int = 24,
):
    """Build a sculpted elliptical arch ring with clean quad topology."""
    pts_in, pts_out = [], []
    for i in range(segments + 1):
        theta = math.pi * i / segments
        cx = math.cos(theta)
        sz = math.sin(theta)
        pts_in.append((cx * rx_inner, spring_z + sz * rz_inner))
        pts_out.append((cx * (rx_inner + thickness), spring_z + sz * (rz_inner + thickness)))

    y0 = y_center - depth * 0.5
    y1 = y_center + depth * 0.5
    ring_verts = []
    for (xi, zi), (xo, zo) in zip(pts_in, pts_out):
        ring_verts.append(
            (
                bm.verts.new((xi, y0, zi)),
                bm.verts.new((xo, y0, zo)),
                bm.verts.new((xo, y1, zo)),
                bm.verts.new((xi, y1, zi)),
            )
        )
    for i in range(segments):
        a0, a1, a2, a3 = ring_verts[i]
        b0, b1, b2, b3 = ring_verts[i + 1]
        bm.faces.new((a0, a1, b1, b0))
        bm.faces.new((a1, a2, b2, b1))
        bm.faces.new((a2, a3, b3, b2))
        bm.faces.new((a3, a0, b0, b3))
    # End caps
    bm.faces.new((ring_verts[0][0], ring_verts[0][3], ring_verts[0][2], ring_verts[0][1]))
    bm.faces.new((ring_verts[-1][0], ring_verts[-1][1], ring_verts[-1][2], ring_verts[-1][3]))


def build_theater(col, mats: dict[str, bpy.types.Material], floor_tex: dict[str, dict[str, bpy.types.Image]], rng: random.Random) -> None:
    # 1. Auditorium floor: finely subdivided concrete/slab grid with displacement + normal maps
    build_displaced_floor(
        "Auditorium_Floor",
        x_min=-HALL_HALF_W - 0.25,
        x_max=HALL_HALF_W + 0.25,
        y_min=AUD_BACK_Y - 0.2,
        y_max=STAGE_FRONT_Y + 0.2,
        z_top=0.0,
        seg_x=128,
        seg_y=112,
        tile_m=3.4,
        mat=mats["floor"],
        disp_image=floor_tex["auditorium"]["disp"],
        disp_strength=0.065,
        col=col,
    )

    # 2a. Stage top floorboards: separate finely subdivided mesh so displacement only affects horizontal planks
    build_displaced_floor(
        "Stage_Floor",
        x_min=-HALL_HALF_W - 0.2,
        x_max=HALL_HALF_W + 0.2,
        y_min=STAGE_FRONT_Y + 0.02,
        y_max=STAGE_BACK_Y + 0.1,
        z_top=STAGE_Z,
        seg_x=136,
        seg_y=76,
        tile_m=2.3,
        mat=mats["stage_floor"],
        disp_image=floor_tex["stage"]["disp"],
        disp_strength=0.036,
        col=col,
    )

    # 2b. Stage vertical apron facade, molded coffer panels, and side steps (undisplaced structural trim)
    bm_stage = bmesh.new()
    # Solid dark sub-deck under planks so deep plank gaps never leak light
    stage_d = STAGE_BACK_Y - STAGE_FRONT_Y
    add_box(bm_stage, (0.0, STAGE_FRONT_Y + stage_d * 0.5, STAGE_Z - 0.16), (HALL_HALF_W * 2 + 0.4, stage_d, 0.22))
    # Stage vertical apron facade + front nose lip
    add_box(bm_stage, (0.0, STAGE_FRONT_Y + 0.14, STAGE_Z * 0.5 - 0.04), (PROSC_HALF_W * 2 + 1.8, 0.28, STAGE_Z - 0.08), subd=2)
    add_box(bm_stage, (0.0, STAGE_FRONT_Y - 0.01, STAGE_Z - 0.03), (PROSC_HALF_W * 2 + 1.85, 0.10, 0.06))
    # Recessed decorative coffers along apron front (with 2 broken/missing for decay!)
    for idx, x in enumerate([-4.4, -2.6, -0.9, 0.9, 2.6, 4.4]):
        add_box(bm_stage, (x, STAGE_FRONT_Y - 0.02, STAGE_Z - 0.10), (1.55, 0.14, 0.14))
        add_box(bm_stage, (x, STAGE_FRONT_Y - 0.02, 0.10), (1.55, 0.12, 0.16))
        if idx not in (2, 4):
            add_box(bm_stage, (x, STAGE_FRONT_Y - 0.01, STAGE_Z * 0.5), (1.28, 0.08, 0.56))
        # Vertical stiles between panels
        add_box(bm_stage, (x - 0.85, STAGE_FRONT_Y - 0.02, STAGE_Z * 0.5), (0.18, 0.14, STAGE_Z - 0.04))
    add_box(bm_stage, (5.25, STAGE_FRONT_Y - 0.02, STAGE_Z * 0.5), (0.18, 0.14, STAGE_Z - 0.04))
    # Stage side steps (left & right)
    for side in (-1.0, 1.0):
        for step in range(4):
            add_box(
                bm_stage,
                (side * (PROSC_HALF_W + 0.72), STAGE_FRONT_Y - 0.18 - step * 0.28, 0.13 + (3 - step) * 0.23),
                (0.95, 0.28, 0.22),
            )
    finalize_mesh("Stage_Apron", bm_stage, mats["stage_wood"], col, smooth=False, displace_amp=0.012, displace_freq=1.4)

    # 3. Main structural plaster shell (walls, spandrels, ceiling perimeter)
    bm_plaster = bmesh.new()
    hall_len = STAGE_FRONT_Y - AUD_BACK_Y
    hall_cy = (AUD_BACK_Y + STAGE_FRONT_Y) * 0.5
    # Side outer walls & back auditorium wall
    for side in (-1.0, 1.0):
        add_box(bm_plaster, (side * (HALL_HALF_W + 0.35), hall_cy, CEIL_Z * 0.5), (0.7, hall_len + 1.4, CEIL_Z + 0.8), subd=4)
    add_box(bm_plaster, (0.0, AUD_BACK_Y - 0.35, CEIL_Z * 0.5), (HALL_HALF_W * 2 + 1.4, 0.7, CEIL_Z + 0.8), subd=3)

    # Proscenium flank walls (framing the arch opening)
    flank_w = HALL_HALF_W - PROSC_HALF_W
    for side in (-1.0, 1.0):
        add_box(
            bm_plaster,
            (side * (PROSC_HALF_W + flank_w * 0.5), STAGE_FRONT_Y + 0.45, CEIL_Z * 0.5),
            (flank_w + 0.2, 0.9, CEIL_Z + 0.4),
            subd=3,
        )
    # Clean curved spandrel wall above the proscenium arch (follows exact outer arch ellipse — no stair steps!)
    arch_rx_out = PROSC_HALF_W + 0.25
    arch_rz_out = (PROSC_CROWN_Z - PROSC_SPRING_Z) + 0.25
    sp_segs = 28
    sp_y0, sp_y1 = STAGE_FRONT_Y + 0.02, STAGE_FRONT_Y + 0.90
    sp_top_z = CEIL_Z + 0.4
    sp_cols = []
    for i in range(sp_segs + 1):
        theta = math.pi * i / sp_segs
        ax = math.cos(theta) * arch_rx_out
        az = PROSC_SPRING_Z + math.sin(theta) * arch_rz_out
        sp_cols.append(
            (
                bm_plaster.verts.new((ax, sp_y0, az)),
                bm_plaster.verts.new((ax, sp_y0, sp_top_z)),
                bm_plaster.verts.new((ax, sp_y1, sp_top_z)),
                bm_plaster.verts.new((ax, sp_y1, az)),
            )
        )
    for i in range(sp_segs):
        a0, a1, a2, a3 = sp_cols[i]
        b0, b1, b2, b3 = sp_cols[i + 1]
        bm_plaster.faces.new((a0, b0, b1, a1))
        bm_plaster.faces.new((a1, b1, b2, a2))
        bm_plaster.faces.new((a2, b2, b3, a3))
        bm_plaster.faces.new((a3, b3, b0, a0))
    bm_plaster.faces.new((sp_cols[0][0], sp_cols[0][1], sp_cols[0][2], sp_cols[0][3]))
    bm_plaster.faces.new((sp_cols[-1][0], sp_cols[-1][3], sp_cols[-1][2], sp_cols[-1][1]))

    # Coffered ceiling beams (decaying Art Deco grid)
    add_box(bm_plaster, (0.0, hall_cy, CEIL_Z + 0.35), (HALL_HALF_W * 2 + 1.2, hall_len + 1.4, 0.35), subd=3)
    for y_beam in [-1.2, -4.0, -6.8, -9.6, -12.4]:
        add_box(bm_plaster, (0.0, y_beam, CEIL_Z - 0.18), (HALL_HALF_W * 2 + 0.2, 0.48, 0.48), subd=2)
    for x_beam in [-5.4, -2.7, 0.0, 2.7, 5.4]:
        add_box(bm_plaster, (x_beam, hall_cy, CEIL_Z - 0.16), (0.42, hall_len, 0.44), subd=2)

    # Side opera box walls, recessed arches & balconies (2 tiers on each side!)
    for side in (-1.0, 1.0):
        wall_x = side * HALL_HALF_W
        # Two grand box bays along Y: near stage (-2.3) and mid hall (-6.8)
        for bay_y in [-2.3, -6.8]:
            # Flanking pilasters
            for dy in (-1.95, 1.95):
                add_box(bm_plaster, (side * (HALL_HALF_W - 0.35), bay_y + dy, CEIL_Z * 0.5), (0.72, 0.58, CEIL_Z - 0.2), subd=2)
            # Lower box balcony floor & curved-feel stepped front parapet (z ~ 2.45)
            add_box(bm_plaster, (side * (HALL_HALF_W - 0.95), bay_y, 2.35), (1.85, 3.65, 0.24), subd=2)
            add_box(bm_plaster, (side * (HALL_HALF_W - 1.75), bay_y, 2.86), (0.28, 3.55, 0.92), subd=2)
            # Cantilevered side returns of balcony box
            for dy in (-1.70, 1.70):
                add_box(bm_plaster, (side * (HALL_HALF_W - 1.05), bay_y + dy, 2.86), (1.55, 0.24, 0.90), subd=1)
            # Upper box balcony (z ~ 5.25)
            add_box(bm_plaster, (side * (HALL_HALF_W - 0.85), bay_y, 5.15), (1.65, 3.65, 0.24), subd=2)
            add_box(bm_plaster, (side * (HALL_HALF_W - 1.58), bay_y, 5.65), (0.26, 3.55, 0.90), subd=2)
            for dy in (-1.70, 1.70):
                add_box(bm_plaster, (side * (HALL_HALF_W - 0.95), bay_y + dy, 5.65), (1.40, 0.24, 0.88), subd=1)
            # Tall dark alcove piers inside box
            add_box(bm_plaster, (wall_x - side * 0.15, bay_y, 7.65), (0.5, 3.5, 1.8), subd=1)

    finalize_mesh("Theater_Plaster_Shell", bm_plaster, mats["plaster"], col, smooth=False, displace_amp=0.032, displace_freq=0.9)

    # 4. Ornate Neo-Baroque / Art Deco Mouldings & Stepped Proscenium Arch
    bm_orn = bmesh.new()
    rz = PROSC_CROWN_Z - PROSC_SPRING_Z
    # 3 concentric stepped proscenium arch bands (rich light-catching relief!)
    add_arch_voussoirs(bm_orn, STAGE_FRONT_Y + 0.18, 0.56, PROSC_HALF_W, rz, PROSC_SPRING_Z, 0.34, segments=28)
    add_arch_voussoirs(bm_orn, STAGE_FRONT_Y - 0.04, 0.42, PROSC_HALF_W + 0.28, rz + 0.28, PROSC_SPRING_Z, 0.38, segments=28)
    add_arch_voussoirs(bm_orn, STAGE_FRONT_Y - 0.16, 0.26, PROSC_HALF_W + 0.62, rz + 0.60, PROSC_SPRING_Z, 0.28, segments=28)
    # Central keystone cartouche at top of proscenium arch
    add_box(bm_orn, (0.0, STAGE_FRONT_Y - 0.22, PROSC_CROWN_Z + 0.36), (0.86, 0.42, 0.95), subd=2)
    add_box(bm_orn, (0.0, STAGE_FRONT_Y - 0.34, PROSC_CROWN_Z + 0.36), (0.50, 0.22, 0.62), subd=1)

    # Vertical stepped proscenium columns + bases + capitals
    for side in (-1.0, 1.0):
        for dx, dy, w, d in [
            (0.16, 0.18, 0.34, 0.56),
            (0.47, -0.04, 0.38, 0.42),
            (0.76, -0.16, 0.28, 0.26),
        ]:
            add_box(bm_orn, (side * (PROSC_HALF_W + dx), STAGE_FRONT_Y + dy, PROSC_SPRING_Z * 0.5), (w, d, PROSC_SPRING_Z + 0.1), subd=2)
        # Plinth base & Corinthian-style stepped capital
        add_box(bm_orn, (side * (PROSC_HALF_W + 0.48), STAGE_FRONT_Y - 0.05, 0.58), (1.12, 0.86, 1.16), subd=1)
        add_box(bm_orn, (side * (PROSC_HALF_W + 0.48), STAGE_FRONT_Y - 0.08, PROSC_SPRING_Z - 0.12), (1.18, 0.92, 0.46), subd=1)

        # Balcony cornice rails, dentil brackets, and medallion reliefs
        for bay_y in [-2.3, -6.8]:
            for tier_z, bx in [(2.86, HALL_HALF_W - 1.75), (5.65, HALL_HALF_W - 1.58)]:
                # Top handrail cornice + bottom molding
                add_box(bm_orn, (side * (bx - 0.06), bay_y, tier_z + 0.48), (0.42, 3.72, 0.16), subd=1)
                add_box(bm_orn, (side * (bx - 0.04), bay_y, tier_z - 0.48), (0.38, 3.68, 0.18), subd=1)
                # Decorative relief panels along balcony front
                for py in (-1.1, 0.0, 1.1):
                    add_box(bm_orn, (side * (bx - 0.15), bay_y + py, tier_z), (0.09, 0.78, 0.54), subd=1)
                # Corbel brackets under balcony
                for cy in (-1.4, -0.48, 0.48, 1.4):
                    add_box(bm_orn, (side * (bx + 0.22), bay_y + cy, tier_z - 0.68), (0.46, 0.18, 0.34), subd=1)
            # Upper cornice running below ceiling
            add_box(bm_orn, (side * (HALL_HALF_W - 0.48), bay_y, CEIL_Z - 0.36), (0.95, 4.1, 0.36), subd=1)

    finalize_mesh("Theater_Ornament", bm_orn, mats["ornament"], col, smooth=False, displace_amp=0.016, displace_freq=2.1)

    # 5. Deep Cavernous Backstage Fly Tower (dark brick, steel rigging, side wings)
    bm_back = bmesh.new()
    back_cy = (STAGE_FRONT_Y + STAGE_BACK_Y) * 0.5 + 0.4
    back_len = STAGE_BACK_Y - STAGE_FRONT_Y + 0.8
    fly_h = 12.2
    add_box(bm_back, (0.0, STAGE_BACK_Y + 0.3, fly_h * 0.5), (HALL_HALF_W * 2 + 1.0, 0.6, fly_h), subd=4)
    for side in (-1.0, 1.0):
        add_box(bm_back, (side * (HALL_HALF_W + 0.25), back_cy, fly_h * 0.5), (0.5, back_len, fly_h), subd=3)
    add_box(bm_back, (0.0, back_cy, fly_h), (HALL_HALF_W * 2 + 1.0, back_len, 0.4), subd=2)
    # Vertical structural brick pilasters & steel rigging columns on back wall
    for bx in [-4.5, -2.25, 0.0, 2.25, 4.5]:
        add_box(bm_back, (bx, STAGE_BACK_Y - 0.18, fly_h * 0.5), (0.36, 0.38, fly_h - 0.4), subd=1)
    # Horizontal stage fly-bars / catwalk girders overhead (catches faint upward rim light)
    for by in [2.0, 4.0, 6.2]:
        for bz in [7.2, 8.9]:
            add_box(bm_back, (0.0, by, bz), (PROSC_HALF_W * 2 + 2.4, 0.12, 0.14))
    # Torn vertical side masking wings flanking stage
    for side in (-1.0, 1.0):
        for wy in [1.8, 4.1, 6.3]:
            add_box(bm_back, (side * (PROSC_HALF_W + 0.35), wy, 4.6), (0.14, 0.95, 7.1), subd=2)
    finalize_mesh("Backstage_FlyTower", bm_back, mats["backstage"], col, smooth=False, displace_amp=0.02, displace_freq=1.2)

    # 6. Fallen plaster rubble, broken timber planks & irregular debris shards
    bm_rub = bmesh.new()
    for _ in range(135):
        if rng.random() < 0.72:
            side = rng.choice([-1.0, 1.0])
            x = side * rng.uniform(1.8, HALL_HALF_W - 0.8)
            y = rng.uniform(AUD_BACK_Y + 1.4, STAGE_FRONT_Y - 0.35)
        else:
            x = rng.uniform(-2.8, 2.8)
            y = rng.uniform(-8.0, STAGE_FRONT_Y - 0.45)
        rad = rng.uniform(0.05, 0.24)
        rot = Euler((rng.uniform(-0.4, 0.4), rng.uniform(-0.4, 0.4), rng.uniform(0.0, math.tau)))
        mat_r = (
            Matrix.Translation((x, y, rad * 0.28))
            @ rot.to_matrix().to_4x4()
            @ Matrix.Diagonal((rng.uniform(0.7, 1.8), rng.uniform(0.6, 1.5), rng.uniform(0.18, 0.55), 1.0))
        )
        bmesh.ops.create_icosphere(bm_rub, subdivisions=1, radius=rad, matrix=mat_r)
    # Broken wooden boards leaning against stage front & scattered on floor
    for x, y, z, rx, ry, rz, l, w in [
        (-2.2, -0.35, 0.28, 0.44, 0.12, 0.25, 1.35, 0.14),
        (1.95, -0.40, 0.25, 0.50, -0.18, -0.32, 1.15, 0.13),
        (-3.6, -2.4, 0.03, 0.03, 0.02, 0.62, 1.65, 0.15),
        (3.2, -3.2, 0.03, -0.02, 0.04, -0.84, 1.45, 0.14),
    ]:
        add_box(bm_rub, (x, y, z), (l, w, 0.032), rot=Euler((rx, ry, rz)), subd=1)
    # Fine flat rubble shards along stage edges (kept clear of CRT tower footprint)
    for _ in range(36):
        side = rng.choice([-1.0, 1.0])
        x = side * rng.uniform(2.0, PROSC_HALF_W - 0.35)
        y = rng.uniform(STAGE_FRONT_Y + 0.35, 4.8)
        rad = rng.uniform(0.04, 0.15)
        rot = Euler((rng.uniform(-0.3, 0.3), rng.uniform(-0.3, 0.3), rng.uniform(0, math.tau)))
        mat_r = (
            Matrix.Translation((x, y, STAGE_Z + rad * 0.22))
            @ rot.to_matrix().to_4x4()
            @ Matrix.Diagonal((rng.uniform(0.8, 1.7), rng.uniform(0.6, 1.4), rng.uniform(0.15, 0.45), 1.0))
        )
        bmesh.ops.create_icosphere(bm_rub, subdivisions=1, radius=rad, matrix=mat_r)
    finalize_mesh("Theater_Rubble", bm_rub, mats["rubble"], col, smooth=False, displace_amp=0.026, displace_freq=5.0)


def add_beveled_box(
    bm: bmesh.types.BMesh,
    center,
    size,
    bevel_w: float = 0.012,
    segments: int = 2,
    rot=None,
    smooth_bevel: bool = True,
):
    """Create a hard-surface beveled box with smooth chamfers and crisp flat walls."""
    mat = Matrix.Translation(Vector(center))
    if rot is not None:
        mat = mat @ rot.to_matrix().to_4x4()
    mat = mat @ Matrix.Diagonal((size[0], size[1], size[2], 1.0))
    ret = bmesh.ops.create_cube(bm, size=1.0, matrix=mat)
    verts = ret["verts"]
    edges = list({e for v in verts for e in v.link_edges})
    if bevel_w > 0.0:
        b = bmesh.ops.bevel(
            bm,
            geom=edges,
            offset=bevel_w,
            segments=segments,
            affect="EDGES",
            clamp_overlap=True,
        )
        if smooth_bevel:
            for f in b["faces"]:
                f.smooth = True
        return b["verts"]
    return verts


def _squircle_ring(cx: float, cz: float, hw: float, hh: float, corner_r: float, corner_segs: int = 4) -> list[tuple[float, float]]:
    """Closed CCW 2D rounded-rectangle perimeter (4 * (corner_segs + 1) points) for authentic CRT apertures."""
    r = min(corner_r, hw * 0.45, hh * 0.45)
    corners = [
        (cx + hw - r, cz - hh + r, -math.pi * 0.5, 0.0),
        (cx + hw - r, cz + hh - r, 0.0, math.pi * 0.5),
        (cx - hw + r, cz + hh - r, math.pi * 0.5, math.pi),
        (cx - hw + r, cz - hh + r, math.pi, math.pi * 1.5),
    ]
    pts = []
    for ox, oz, a0, a1 in corners:
        for i in range(corner_segs + 1):
            a = a0 + (a1 - a0) * (i / corner_segs)
            pts.append((ox + math.cos(a) * r, oz + math.sin(a) * r))
    return pts


def _bridge_loops(bm: bmesh.types.BMesh, loop_a: list, loop_b: list, smooth: bool = False) -> None:
    n = len(loop_a)
    for i in range(n):
        j = (i + 1) % n
        f = bm.faces.new((loop_a[i], loop_a[j], loop_b[j], loop_b[i]))
        f.smooth = smooth


def add_recessed_crt_bezel(
    bm_body: bmesh.types.BMesh,
    bm_trim: bmesh.types.BMesh,
    cx: float,
    cz: float,
    screen_w: float,
    screen_h: float,
    y_base: float,
    protrude: float,
    frame_w: float,
    corner_r: float,
    chrome_bead: bool = False,
) -> None:
    """Build a true 3D rounded-corner CRT bezel funnel with sloped shadow-mask recess."""
    hw = screen_w * 0.5
    hh = screen_h * 0.5
    # 5 concentric squircle rings: back anchor -> front outer lip -> beveled inner rim -> deep mask throat
    specs = [
        (hw + frame_w, hh + frame_w, corner_r + frame_w * 0.65, y_base + 0.010),
        (hw + frame_w * 0.92, hh + frame_w * 0.92, corner_r + frame_w * 0.55, y_base - protrude),
        (hw + frame_w * 0.28, hh + frame_w * 0.28, corner_r + frame_w * 0.16, y_base - protrude - 0.004),
        (hw + 0.005, hh + 0.005, corner_r, y_base - protrude * 0.35),
        (hw - 0.010, hh - 0.010, max(0.012, corner_r * 0.85), y_base + 0.016),
    ]
    rings = []
    for rhw, rhh, rr, ry in specs:
        pts = _squircle_ring(cx, cz, rhw, rhh, rr, corner_segs=4)
        rings.append([bm_body.verts.new((px, ry, pz)) for px, pz in pts])
    for k in range(len(rings) - 1):
        _bridge_loops(bm_body, rings[k], rings[k + 1], smooth=(k in (1, 2)))

    if chrome_bead:
        # Thin gleaming brushed-chrome trim ring around the rounded CRT aperture (classic 70s Sony KV look)
        bead_specs = [
            (hw + frame_w * 0.48, hh + frame_w * 0.48, corner_r + frame_w * 0.30, y_base - protrude + 0.002),
            (hw + frame_w * 0.42, hh + frame_w * 0.42, corner_r + frame_w * 0.25, y_base - protrude - 0.009),
            (hw + frame_w * 0.24, hh + frame_w * 0.24, corner_r + frame_w * 0.14, y_base - protrude - 0.009),
            (hw + frame_w * 0.20, hh + frame_w * 0.20, corner_r + frame_w * 0.12, y_base - protrude + 0.002),
        ]
        brings = []
        for rhw, rhh, rr, ry in bead_specs:
            pts = _squircle_ring(cx, cz, rhw, rhh, rr, corner_segs=4)
            brings.append([bm_trim.verts.new((px, ry, pz)) for px, pz in pts])
        for k in range(len(brings) - 1):
            _bridge_loops(bm_trim, brings[k], brings[k + 1], smooth=True)


def add_knurled_dial(bm: bmesh.types.BMesh, center: Vector, radius: float, depth: float, pointer: bool = True) -> None:
    """Vintage rotary dial: beveled outer collar, knurled/fluted cylinder knob, and front pointer ridge."""
    rot_x = Euler((math.pi * 0.5, 0.0, 0.0)).to_matrix().to_4x4()
    # Mounting collar ring
    m_col = Matrix.Translation((center.x, center.y - depth * 0.15, center.z)) @ rot_x
    r_col = bmesh.ops.create_cone(
        bm, cap_ends=True, cap_tris=False, segments=16, radius1=radius * 1.18, radius2=radius * 1.06, depth=depth * 0.35, matrix=m_col
    )
    for f in {f for v in r_col["verts"] for f in v.link_faces}:
        f.smooth = True
    # Main tapered fluted knob barrel
    m_knob = Matrix.Translation((center.x, center.y - depth * 0.62, center.z)) @ rot_x
    r_knob = bmesh.ops.create_cone(
        bm, cap_ends=True, cap_tris=False, segments=14, radius1=radius * 0.94, radius2=radius * 0.80, depth=depth * 0.78, matrix=m_knob
    )
    for f in {f for v in r_knob["verts"] for f in v.link_faces}:
        f.smooth = True
    # Raised pointer bar on dial face
    if pointer:
        add_beveled_box(
            bm,
            (center.x, center.y - depth * 1.03, center.z),
            (radius * 0.32, depth * 0.24, radius * 1.48),
            bevel_w=min(0.0025, radius * 0.08),
            segments=1,
            rot=Euler((0.0, math.radians(28.0), 0.0)),
        )


def add_rack_handle(bm: bmesh.types.BMesh, x: float, y_front: float, cz: float, height: float, protrude: float, radius: float = 0.0085) -> None:
    """Sony PVM front U-shaped metal rack carry handle with top/bottom mounting flanges & hex bolts."""
    rot_x = Euler((math.pi * 0.5, 0.0, 0.0)).to_matrix().to_4x4()
    half_h = height * 0.5
    # Vertical cylindrical grip bar
    m_bar = Matrix.Translation((x, y_front - protrude, cz))
    r_bar = bmesh.ops.create_cone(
        bm, cap_ends=True, cap_tris=False, segments=10, radius1=radius, radius2=radius, depth=height + radius * 1.8, matrix=m_bar
    )
    for f in {f for v in r_bar["verts"] for f in v.link_faces}:
        f.smooth = True
    # Top & bottom horizontal standoffs + mounting plates + bolt heads
    for dz in (-half_h, half_h):
        m_arm = Matrix.Translation((x, y_front - protrude * 0.5, cz + dz)) @ rot_x
        r_arm = bmesh.ops.create_cone(
            bm, cap_ends=True, cap_tris=False, segments=10, radius1=radius * 0.95, radius2=radius * 0.95, depth=protrude, matrix=m_arm
        )
        for f in {f for v in r_arm["verts"] for f in v.link_faces}:
            f.smooth = True
        add_beveled_box(bm, (x, y_front - 0.006, cz + dz), (radius * 3.1, 0.012, radius * 3.8), bevel_w=0.002, segments=1)


def add_side_vents(bm: bmesh.types.BMesh, x_side: float, y0: float, y1: float, z0: float, z1: float, count: int, sign_x: float) -> None:
    """Protruding crisp horizontal cooling louver ribs along CRT cabinet sides."""
    span = z1 - z0
    step = span / max(1, count)
    depth_y = y1 - y0
    cy = (y0 + y1) * 0.5
    for k in range(count):
        z = z0 + (k + 0.5) * step
        add_box(bm, (x_side + sign_x * 0.004, cy, z), (0.009, depth_y, step * 0.42))


def add_rabbit_ear_antenna(bm: bmesh.types.BMesh, base: Vector, length: float = 0.52, spread_deg: float = 34.0, tilt_back_deg: float = 14.0) -> None:
    """Vintage twin telescoping V-shaped rabbit-ear antenna with sloped base puck and ball tips."""
    # Mounting base puck on top of TV
    add_beveled_box(bm, (base.x, base.y, base.z + 0.016), (0.11, 0.08, 0.032), bevel_w=0.006, segments=2)
    for side in (-1.0, 1.0):
        rot = Euler((math.radians(-tilt_back_deg), math.radians(side * spread_deg), 0.0), "XYZ")
        axis = rot.to_matrix() @ Vector((0.0, 0.0, 1.0))
        # Lower thicker telescoping tube + upper thin extension rod
        for seg_i, (t0, t1, r0, r1) in enumerate([(0.0, 0.52, 0.0048, 0.0038), (0.50, 1.0, 0.0030, 0.0020)]):
            mid = base + Vector((side * 0.022, 0.0, 0.026)) + axis * (length * (t0 + t1) * 0.5)
            m_rod = Matrix.Translation(mid) @ rot.to_matrix().to_4x4()
            r_rod = bmesh.ops.create_cone(
                bm, cap_ends=True, cap_tris=False, segments=8, radius1=r0, radius2=r1, depth=length * (t1 - t0), matrix=m_rod
            )
            for f in {f for v in r_rod["verts"] for f in v.link_faces}:
                f.smooth = True
        tip = base + Vector((side * 0.022, 0.0, 0.026)) + axis * length
        r_tip = bmesh.ops.create_icosphere(bm, subdivisions=1, radius=0.0055, matrix=Matrix.Translation(tip))
        for f in {f for v in r_tip["verts"] for f in v.link_faces}:
            f.smooth = True


def build_curved_crt_glass(
    bm_screen: bmesh.types.BMesh,
    cx: float,
    cz: float,
    screen_w: float,
    screen_h: float,
    y_edge: float,
    bulge: float,
    corner_ratio: float = 0.22,
    trinitron_cyl: bool = False,
) -> None:
    """Subdivided convex CRT glass tube with true rounded squircle corners tucked cleanly inside the bezel."""
    nx, nz = 8, 8
    hw = screen_w * 0.5
    hh = screen_h * 0.5
    k = corner_ratio
    grid = []
    for iz in range(nz + 1):
        v = iz / nz * 2.0 - 1.0
        row = []
        for ix in range(nx + 1):
            u = ix / nx * 2.0 - 1.0
            # Map square [-1,1]^2 smoothly onto a rounded-corner squircle so glass corners match the CRT mask
            au, av = abs(u), abs(v)
            r_inf = max(au, av)
            su, sv = u, v
            if r_inf > 1e-5:
                nu, nv = au / r_inf, av / r_inf
                cu, cv = max(0.0, nu - (1.0 - k)), max(0.0, nv - (1.0 - k))
                cd = math.hypot(cu, cv)
                if cd > k:
                    nu = (1.0 - k) + cu * (k / cd)
                    nv = (1.0 - k) + cv * (k / cd)
                su = math.copysign(nu * r_inf, u)
                sv = math.copysign(nv * r_inf, v)
            if trinitron_cyl:
                # Sony Trinitron aperture-grille tubes curve mainly horizontally with subtle vertical bow
                dome = max(0.0, 1.0 - 0.82 * su * su - 0.18 * sv * sv)
            else:
                # Classic spherical shadow-mask pillow bulge
                dome = max(0.0, 1.0 - 0.62 * su * su - 0.62 * sv * sv + 0.24 * su * su * sv * sv)
            dy = -bulge * dome
            x = cx + su * hw
            z = cz + sv * hh
            row.append(bm_screen.verts.new((x, y_edge + dy, z)))
        grid.append(row)
    uv_layer = bm_screen.loops.layers.uv.verify()
    for iz in range(nz):
        for ix in range(nx):
            f = bm_screen.faces.new((grid[iz][ix], grid[iz][ix + 1], grid[iz + 1][ix + 1], grid[iz + 1][ix]))
            f.smooth = True
            for loop in f.loops:
                co = loop.vert.co
                loop[uv_layer].uv = ((co.x - cx) / screen_w + 0.5, (co.z - cz) / screen_h + 0.5)


def build_crt_unit(
    idx: int,
    width: float,
    height: float,
    depth: float,
    location: Vector,
    rotation: Euler,
    role: str,
    archetype: str,
    col,
    mats: dict[str, bpy.types.Material],
    antenna: bool = False,
) -> dict:
    """Build one of 5 distinct high-detail vintage CRT archetypes with beveled housings and rounded CRT masks."""
    bm_body = bmesh.new()
    bm_trim = bmesh.new()
    bm_screen = bmesh.new()

    front_y = -depth * 0.5
    # Main cabinet starts slightly behind the bezel lip so the squircle funnel has a true dark cavity!
    shell_front_y = front_y + 0.022
    front_d = depth * (0.68 if archetype in ("pvm", "cctv_mini") else 0.58)
    y_mid = shell_front_y + front_d
    y_back = depth * 0.5

    # 1. Outer beveled housing shell & archetype-specific proportions
    outer_bevel = {
        "pvm": 0.011,
        "classic_70s": 0.016,
        "trinitron_80s": 0.026,
        "dark_90s": 0.022,
        "cctv_mini": 0.010,
    }[archetype]
    add_beveled_box(
        bm_body,
        (0.0, shell_front_y + front_d * 0.5, height * 0.5),
        (width, front_d, height),
        bevel_w=min(outer_bevel, width * 0.05),
        segments=2,
    )
    # Molded front/rear casing seam groove ring
    add_box(bm_body, (0.0, y_mid - 0.010, height * 0.5), (width + 0.008, 0.014, height + 0.006))

    # Stepped/tapered rear CRT cathode-tube enclosure
    rear_w0, rear_h0 = width * 0.86, height * 0.84
    rear_w1, rear_h1 = width * (0.64 if archetype == "pvm" else 0.48), height * (0.62 if archetype == "pvm" else 0.46)
    cz_rear = height * 0.50
    v0 = [
        bm_body.verts.new((-rear_w0 * 0.5, y_mid, cz_rear - rear_h0 * 0.5)),
        bm_body.verts.new((rear_w0 * 0.5, y_mid, cz_rear - rear_h0 * 0.5)),
        bm_body.verts.new((rear_w0 * 0.5, y_mid, cz_rear + rear_h0 * 0.5)),
        bm_body.verts.new((-rear_w0 * 0.5, y_mid, cz_rear + rear_h0 * 0.5)),
    ]
    v1 = [
        bm_body.verts.new((-rear_w1 * 0.5, y_back, cz_rear - rear_h1 * 0.5)),
        bm_body.verts.new((rear_w1 * 0.5, y_back, cz_rear - rear_h1 * 0.5)),
        bm_body.verts.new((rear_w1 * 0.5, y_back, cz_rear + rear_h1 * 0.5)),
        bm_body.verts.new((-rear_w1 * 0.5, y_back, cz_rear + rear_h1 * 0.5)),
    ]
    for k in range(4):
        bm_body.faces.new((v0[k], v0[(k + 1) % 4], v1[(k + 1) % 4], v1[k]))
    bm_body.faces.new((v1[0], v1[1], v1[2], v1[3]))
    # Rear cathode-neck vent cap box
    add_beveled_box(bm_body, (0.0, y_back + 0.018, cz_rear), (rear_w1 * 0.52, 0.042, rear_h1 * 0.46), bevel_w=0.006, segments=1)
    # Rubberized base feet
    for fx in (-width * 0.37, width * 0.37):
        for fy in (shell_front_y + 0.06, y_mid - 0.06):
            add_beveled_box(bm_body, (fx, fy, 0.010), (0.055, 0.055, 0.020), bevel_w=0.004, segments=1)

    # 2. Archetype-specific screen framing, bezel silhouette, knobs, buttons, handles & vents
    if archetype == "pvm":
        # Sony PVM-1341 broadcast monitor: centered screen, bottom full-width control deck, twin front rack handles
        screen_w = width * 0.74
        screen_h = height * 0.68
        screen_cx = 0.0
        screen_cz = height * 0.57
        bulge = min(0.028, screen_w * 0.055)
        add_recessed_crt_bezel(
            bm_body, bm_trim, screen_cx, screen_cz, screen_w, screen_h,
            y_base=shell_front_y, protrude=0.036, frame_w=width * 0.055, corner_r=min(screen_w, screen_h) * 0.09, chrome_bead=True,
        )
        build_curved_crt_glass(bm_screen, screen_cx, screen_cz, screen_w, screen_h, shell_front_y + 0.008, bulge, corner_ratio=0.14, trinitron_cyl=True)

        # Twin iconic front U-shaped metal rack-mount carry handles flanking the monitor
        for side in (-1.0, 1.0):
            add_rack_handle(bm_trim, side * (width * 0.455), shell_front_y - 0.016, height * 0.54, height * 0.56, protrude=0.046, radius=max(0.007, width * 0.014))
            add_side_vents(bm_body, side * (width * 0.5), shell_front_y + 0.05, y_mid - 0.05, height * 0.25, height * 0.80, count=8, sign_x=side)
            # Top stacking corner rails
            add_beveled_box(bm_trim, (side * width * 0.42, shell_front_y + front_d * 0.5, height + 0.008), (0.028, front_d * 0.78, 0.016), bevel_w=0.003, segments=1)

        # Full-width recessed bottom broadcast control panel
        ctrl_z = height * 0.11
        add_beveled_box(bm_trim, (0.0, shell_front_y - 0.016, ctrl_z), (width * 0.86, 0.026, height * 0.14), bevel_w=0.004, segments=1)
        # Left power rocker switch + indicator bezel
        add_beveled_box(bm_body, (-width * 0.36, shell_front_y - 0.032, ctrl_z), (0.032, 0.018, 0.026), bevel_w=0.003, segments=1)
        add_beveled_box(bm_trim, (-width * 0.28, shell_front_y - 0.030, ctrl_z + 0.014), (0.014, 0.010, 0.010), bevel_w=0.002, segments=1)
        # 5 precision square input selector push-buttons (Line A / B / RGB / Underscan / Pulse)
        for bi in range(5):
            bx = -width * 0.20 + bi * (width * 0.052)
            add_beveled_box(bm_trim, (bx, shell_front_y - 0.032, ctrl_z + 0.014), (0.020, 0.014, 0.014), bevel_w=0.002, segments=1)
            add_beveled_box(bm_body, (bx, shell_front_y - 0.030, ctrl_z - 0.014), (0.018, 0.010, 0.010), bevel_w=0.001, segments=1)
        # 5 small calibration rotary knobs on bottom right (Phase / Chroma / Brightness / Contrast / H-Hold)
        for ki in range(5):
            kx = width * 0.09 + ki * (width * 0.072)
            add_knurled_dial(bm_trim, Vector((kx, shell_front_y - 0.026, ctrl_z)), radius=width * 0.022, depth=0.020, pointer=False)
        # Top-center nameplate strip ("PVM / TRINITRON" silhouette)
        add_beveled_box(bm_trim, (0.0, shell_front_y - 0.038, height * 0.945), (width * 0.22, 0.008, 0.018), bevel_w=0.002, segments=1)
        # Rear BNC coax connector bank
        rot_x = Euler((math.pi * 0.5, 0.0, 0.0)).to_matrix().to_4x4()
        for bi in range(4):
            bx = -width * 0.16 + bi * (width * 0.09)
            m_bnc = Matrix.Translation((bx, y_back + 0.022, height * 0.28)) @ rot_x
            bmesh.ops.create_cone(bm_trim, cap_ends=True, segments=8, radius1=0.010, radius2=0.008, depth=0.026, matrix=m_bnc)

    elif archetype == "classic_70s":
        # Sony KV-1300E / 1970s hooded wooden/metal TV: right dual oversized dials + chrome trim + deep speaker louvers
        panel_w = width * 0.21
        screen_w = width - panel_w - width * 0.14
        screen_h = height * 0.74
        screen_cx = -panel_w * 0.45
        screen_cz = height * 0.51
        bulge = min(0.034, screen_w * 0.072)
        # Hooded overhanging outer rim around front perimeter
        hood_t = 0.024
        add_beveled_box(bm_body, (0.0, shell_front_y - 0.016, height - hood_t * 0.5), (width + 0.012, 0.038, hood_t), bevel_w=0.005, segments=1)
        add_beveled_box(bm_body, (0.0, shell_front_y - 0.016, hood_t * 0.5), (width + 0.012, 0.038, hood_t), bevel_w=0.005, segments=1)
        for side in (-1.0, 1.0):
            add_beveled_box(bm_body, (side * (width * 0.5 - hood_t * 0.35), shell_front_y - 0.016, height * 0.5), (hood_t, 0.038, height), bevel_w=0.005, segments=1)
            add_side_vents(bm_body, side * (width * 0.5), shell_front_y + 0.08, y_mid - 0.04, height * 0.30, height * 0.76, count=6, sign_x=side)

        add_recessed_crt_bezel(
            bm_body, bm_trim, screen_cx, screen_cz, screen_w, screen_h,
            y_base=shell_front_y, protrude=0.032, frame_w=width * 0.052, corner_r=min(screen_w, screen_h) * 0.14, chrome_bead=True,
        )
        build_curved_crt_glass(bm_screen, screen_cx, screen_cz, screen_w, screen_h, shell_front_y + 0.008, bulge, corner_ratio=0.22)

        # Brushed trim right control fascia
        px = width * 0.5 - panel_w * 0.56
        add_beveled_box(bm_trim, (px, shell_front_y - 0.012, height * 0.50), (panel_w * 0.86, 0.022, height * 0.84), bevel_w=0.004, segments=1)
        # Dual oversized knurled VHF/UHF rotary channel dials
        add_knurled_dial(bm_trim, Vector((px, shell_front_y - 0.020, height * 0.76)), radius=panel_w * 0.30, depth=0.032, pointer=True)
        add_knurled_dial(bm_trim, Vector((px, shell_front_y - 0.020, height * 0.58)), radius=panel_w * 0.28, depth=0.030, pointer=True)
        # Trio of vertical fine-tune / volume / power mini knobs
        for ki, kz in enumerate((0.44, 0.36, 0.28)):
            kx = px + (-0.22 if ki % 2 == 0 else 0.18) * panel_w
            add_knurled_dial(bm_trim, Vector((kx, shell_front_y - 0.020, height * kz)), radius=panel_w * 0.12, depth=0.022, pointer=False)
        # Deeply slatted lower speaker grille + brand badge
        for s in range(7):
            sz = height * (0.11 + s * 0.022)
            add_box(bm_body, (px, shell_front_y - 0.026, sz), (panel_w * 0.72, 0.010, 0.009))
        add_beveled_box(bm_trim, (screen_cx - screen_w * 0.28, shell_front_y - 0.034, height * 0.075), (width * 0.18, 0.008, 0.018), bevel_w=0.002, segments=1)

    elif archetype == "trinitron_80s":
        # Sony Trinitron PRL / thick softly rounded 80s shell: lower-left vertical speaker grille, lower-right 1-8 buttons, side RCA jacks
        screen_w = width * 0.76
        screen_h = height * 0.67
        screen_cx = 0.0
        screen_cz = height * 0.57
        bulge = min(0.032, screen_w * 0.068)
        add_recessed_crt_bezel(
            bm_body, bm_trim, screen_cx, screen_cz, screen_w, screen_h,
            y_base=shell_front_y, protrude=0.040, frame_w=width * 0.062, corner_r=min(screen_w, screen_h) * 0.16, chrome_bead=False,
        )
        build_curved_crt_glass(bm_screen, screen_cx, screen_cz, screen_w, screen_h, shell_front_y + 0.008, bulge, corner_ratio=0.24, trinitron_cyl=True)

        # Lower bezel shelf with left vertical speaker slots + right 2x4 numbered preset buttons
        bar_z = height * 0.115
        add_beveled_box(bm_trim, (0.0, shell_front_y - 0.024, bar_z), (width * 0.86, 0.022, height * 0.13), bevel_w=0.005, segments=1)
        for s in range(9):
            sx = -width * 0.38 + s * (width * 0.032)
            add_box(bm_body, (sx, shell_front_y - 0.036, bar_z), (0.007, 0.009, height * 0.095))
        # 2 rows x 4 columns channel preset buttons + right power/volume knob
        for row_i, dz in enumerate((-0.015, 0.015)):
            for col_i in range(4):
                bx = -width * 0.02 + col_i * (width * 0.064)
                add_beveled_box(bm_body, (bx, shell_front_y - 0.038, bar_z + dz), (0.024, 0.012, 0.016), bevel_w=0.002, segments=1)
        add_knurled_dial(bm_trim, Vector((width * 0.34, shell_front_y - 0.034, bar_z)), radius=width * 0.036, depth=0.024, pointer=False)
        # Side recessed RCA input pocket on right flank
        add_beveled_box(bm_trim, (width * 0.502, shell_front_y + 0.10, height * 0.24), (0.014, 0.11, 0.055), bevel_w=0.003, segments=1)
        rot_y = Euler((0.0, math.pi * 0.5, 0.0)).to_matrix().to_4x4()
        for ji in range(3):
            m_rca = Matrix.Translation((width * 0.510, shell_front_y + 0.068 + ji * 0.032, height * 0.24)) @ rot_y
            bmesh.ops.create_cone(bm_body, cap_ends=True, segments=8, radius1=0.008, radius2=0.007, depth=0.014, matrix=m_rca)
        for side in (-1.0, 1.0):
            add_side_vents(bm_body, side * (width * 0.5), shell_front_y + 0.14, y_mid - 0.04, height * 0.45, height * 0.84, count=5, sign_x=side)

    elif archetype == "dark_90s":
        # Panasonic-style 90s charcoal plastic TV: overhanging brow, full-width bottom chin with ajar control door & side grips
        screen_w = width * 0.78
        screen_h = height * 0.69
        screen_cx = 0.0
        screen_cz = height * 0.56
        bulge = min(0.030, screen_w * 0.062)
        # Overhanging top brow & stepped bottom chin lip
        add_beveled_box(bm_body, (0.0, shell_front_y - 0.028, height * 0.96), (width * 0.96, 0.042, height * 0.08), bevel_w=0.009, segments=2)
        add_beveled_box(bm_body, (0.0, shell_front_y - 0.030, height * 0.085), (width * 0.95, 0.048, height * 0.16), bevel_w=0.008, segments=2)

        add_recessed_crt_bezel(
            bm_body, bm_trim, screen_cx, screen_cz, screen_w, screen_h,
            y_base=shell_front_y, protrude=0.034, frame_w=width * 0.056, corner_r=min(screen_w, screen_h) * 0.15, chrome_bead=False,
        )
        build_curved_crt_glass(bm_screen, screen_cx, screen_cz, screen_w, screen_h, shell_front_y + 0.008, bulge, corner_ratio=0.22)

        # Flanking micro speaker grilles on chin + slightly ajar flip-down control door (lived-in decay!)
        chin_z = height * 0.085
        for side in (-1.0, 1.0):
            for s in range(4):
                add_box(bm_trim, (side * width * 0.34, shell_front_y - 0.054, chin_z - 0.024 + s * 0.015), (width * 0.18, 0.008, 0.007))
            # Recessed side carry handle indent + rear vents
            add_beveled_box(bm_trim, (side * width * 0.50, shell_front_y + front_d * 0.42, height * 0.62), (0.014, 0.13, 0.05), bevel_w=0.003, segments=1)
            add_side_vents(bm_body, side * (width * 0.5), y_mid - 0.14, y_mid - 0.03, height * 0.22, height * 0.82, count=7, sign_x=side)
        door_tilt = math.radians(32.0 if idx in (7, 10) else 0.0)
        add_beveled_box(
            bm_trim,
            (0.0, shell_front_y - (0.064 if door_tilt > 0 else 0.054), chin_z - (0.012 if door_tilt > 0 else 0.0)),
            (width * 0.28, 0.012, height * 0.095),
            bevel_w=0.002,
            segments=1,
            rot=Euler((door_tilt, 0.0, 0.0)),
        )
        # Tiny buttons revealed behind the control door
        for bi in range(4):
            add_box(bm_body, (-width * 0.09 + bi * width * 0.06, shell_front_y - 0.052, chin_z), (0.016, 0.010, 0.012))

    else:
        # "cctv_mini": Compact industrial metal security/studio cube monitor (great for upper & crown tiers!)
        screen_w = width * 0.77
        screen_h = height * 0.68
        screen_cx = 0.0
        screen_cz = height * 0.56
        bulge = min(0.022, screen_w * 0.060)
        add_recessed_crt_bezel(
            bm_body, bm_trim, screen_cx, screen_cz, screen_w, screen_h,
            y_base=shell_front_y, protrude=0.028, frame_w=width * 0.058, corner_r=min(screen_w, screen_h) * 0.13, chrome_bead=True,
        )
        build_curved_crt_glass(bm_screen, screen_cx, screen_cz, screen_w, screen_h, shell_front_y + 0.007, bulge, corner_ratio=0.18)

        # Single top recessed industrial carry handle + top vent louvers
        h_w = width * 0.44
        add_beveled_box(bm_trim, (0.0, shell_front_y + front_d * 0.45, height + 0.028), (h_w, 0.018, 0.014), bevel_w=0.003, segments=1)
        for side in (-1.0, 1.0):
            add_beveled_box(bm_trim, (side * (h_w * 0.45), shell_front_y + front_d * 0.45, height + 0.014), (0.018, 0.022, 0.028), bevel_w=0.002, segments=1)
            add_side_vents(bm_body, side * (width * 0.5), shell_front_y + 0.04, y_mid - 0.04, height * 0.30, height * 0.78, count=5, sign_x=side)
        # Compact bottom control bar with 3 micro knobs + power toggle switch
        ctrl_z = height * 0.105
        add_beveled_box(bm_trim, (0.0, shell_front_y - 0.015, ctrl_z), (width * 0.84, 0.022, height * 0.13), bevel_w=0.003, segments=1)
        add_beveled_box(bm_body, (-width * 0.32, shell_front_y - 0.028, ctrl_z), (0.022, 0.016, 0.020), bevel_w=0.002, segments=1)
        for ki in range(3):
            add_knurled_dial(bm_trim, Vector((width * (0.02 + ki * 0.13), shell_front_y - 0.022, ctrl_z)), radius=width * 0.036, depth=0.018, pointer=False)

    # Optional vintage rabbit-ear antenna on select upper/exposed units
    if antenna:
        add_rabbit_ear_antenna(bm_trim, Vector((0.0, shell_front_y + front_d * 0.58, height)), length=min(0.58, height * 1.15))

    # Transform local CRT geometry to world pose
    xform = Matrix.Translation(location) @ rotation.to_matrix().to_4x4()
    bmesh.ops.transform(bm_body, matrix=xform, verts=bm_body.verts)
    bmesh.ops.transform(bm_trim, matrix=xform, verts=bm_trim.verts)
    bmesh.ops.transform(bm_screen, matrix=xform, verts=bm_screen.verts)

    # Keep per-face smooth flags (bevels/knobs/handles silky smooth, flat cabinet walls crisp!)
    def finalize_hard_surface(name: str, bm: bmesh.types.BMesh, mat, uv_scale: float):
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        set_box_uvs(bm, scale=uv_scale)
        mesh = bpy.data.meshes.new(name + "Mesh")
        bm.to_mesh(mesh)
        bm.free()
        mesh.materials.append(mat)
        obj = bpy.data.objects.new(name, mesh)
        link_obj(obj, col)
        return obj

    body_obj = finalize_hard_surface(f"CRT_{idx:02d}_Body", bm_body, mats["crt_body"], uv_scale=1.6)
    trim_obj = finalize_hard_surface(f"CRT_{idx:02d}_Trim", bm_trim, mats["crt_trim"], uv_scale=2.2)

    screen_mat = mats["crt_hero"] if role == "hero" else (mats["crt_lit"] if role == "lit" else mats["crt_dark"])
    bmesh.ops.recalc_face_normals(bm_screen, faces=bm_screen.faces)
    screen_mesh = bpy.data.meshes.new(f"CRT_{idx:02d}_ScreenMesh")
    bm_screen.to_mesh(screen_mesh)
    bm_screen.free()
    for p in screen_mesh.polygons:
        p.use_smooth = True
    screen_mesh.materials.append(screen_mat)
    screen_obj = bpy.data.objects.new(f"CRT_{idx:02d}_Screen_{role}", screen_mesh)
    link_obj(screen_obj, col)

    # Exact screen center & orthonormal basis in Blender Z-up -> Belfast Y-up: (x, z, -y)
    local_center = Vector((screen_cx, shell_front_y + 0.008 - bulge, screen_cz))
    world_center_zup = xform @ local_center
    rot_m = rotation.to_matrix()
    n_zup = (rot_m @ Vector((0.0, -1.0, 0.0))).normalized()
    r_zup = (rot_m @ Vector((1.0, 0.0, 0.0))).normalized()
    u_zup = (rot_m @ Vector((0.0, 0.0, 1.0))).normalized()

    def to_belfast(v: Vector) -> list[float]:
        return [round(float(v.x), 6), round(float(v.z), 6), round(float(-v.y), 6)]

    return {
        "id": idx,
        "name": screen_obj.name,
        "archetype": archetype,
        "role": role,
        "center": to_belfast(world_center_zup),
        "normal": to_belfast(n_zup),
        "right": to_belfast(r_zup),
        "up": to_belfast(u_zup),
        "width": round(float(screen_w), 5),
        "height": round(float(screen_h), 5),
        "cabinet_size": [round(width, 4), round(height, 4), round(depth, 4)],
        "_zup_center": world_center_zup,
        "_zup_normal": n_zup,
        "_zup_top_z": location.z + height,
        "_objects": (body_obj, trim_obj, screen_obj),
    }


def add_cable_mesh(name: str, points: list[Vector], radius: float, col, mat) -> None:
    """Create a smooth low-poly hanging cable tube mesh (GLB-ready)."""
    curve_data = bpy.data.curves.new(name + "Curve", type="CURVE")
    curve_data.dimensions = "3D"
    curve_data.bevel_depth = radius
    curve_data.bevel_resolution = 2
    curve_data.resolution_u = 8
    spline = curve_data.splines.new("POLY")
    spline.points.add(len(points) - 1)
    for i, p in enumerate(points):
        spline.points[i].co = (p.x, p.y, p.z, 1.0)
    # Catmull-Rom smoothing via NURBS
    spline.type = "NURBS"
    spline.use_endpoint_u = True
    tmp_obj = bpy.data.objects.new(name + "Tmp", curve_data)
    link_obj(tmp_obj, col)
    depsgraph = bpy.context.evaluated_depsgraph_get()
    eval_obj = tmp_obj.evaluated_get(depsgraph)
    mesh = bpy.data.meshes.new_from_object(eval_obj)
    mesh.name = name + "Mesh"
    bm = bmesh.new()
    bm.from_mesh(mesh)
    set_box_uvs(bm, scale=4.0)
    bm.to_mesh(mesh)
    bm.free()
    bpy.data.objects.remove(tmp_obj, do_unlink=True)
    bpy.data.curves.remove(curve_data)
    for p in mesh.polygons:
        p.use_smooth = True
    mesh.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh)
    link_obj(obj, col)


def build_crt_tower(col, mats: dict[str, bpy.types.Material]) -> list[dict]:
    """Build an asymmetrical, organically staggered 24-unit CRT tower mixing 5 vintage archetypes.

    Keeps CRT #15 as the sole particle emitter ('hero') and exactly 5 static 'lit' screens
    to match experiments/abandoned_theater/src/scene.rs without any Rust changes.
    """
    base_y = 2.55
    # Tuple: (x, y_off, z_off, w, h, d, pitch_deg, roll_deg, yaw_deg, role, archetype, antenna)
    layout = [
        # --- Tier 0: Grounded foundation row (wide irregular footprint, z = 0.0) ---
        (-1.18, 0.14, 0.00, 0.74, 0.62, 0.56,  0.0,  0.0, -18.0, "dark", "classic_70s",   False),
        (-0.42, -0.05, 0.00, 0.72, 0.60, 0.55, 0.0,  0.0,  -4.0, "lit",  "classic_70s",   False),
        ( 0.34, 0.08, 0.00, 0.68, 0.58, 0.54,  0.0,  0.0,  11.0, "dark", "pvm",           False),
        ( 1.04, 0.22, 0.00, 0.62, 0.52, 0.50,  0.0,  0.0,  26.0, "dark", "trinitron_80s", False),
        (-0.78, 0.68, 0.00, 0.66, 0.56, 0.52,  0.0,  0.0, -28.0, "dark", "trinitron_80s", False),
        ( 0.12, 0.66, 0.00, 0.68, 0.58, 0.54,  0.0,  0.0,   6.0, "dark", "dark_90s",      False),
        ( 0.88, 0.72, 0.00, 0.58, 0.50, 0.48,  0.0,  0.0,  32.0, "dark", "classic_70s",   False),
        # --- Tier 1: Second level (staggered bridges, varied vintage casings) ---
        (-1.02, 0.18, 0.61, 0.58, 0.50, 0.48,  2.0, -4.5, -14.0, "dark", "dark_90s",      False),
        (-0.34, 0.02, 0.59, 0.64, 0.54, 0.50,  1.5,  3.0,  -9.0, "dark", "pvm",           False),
        ( 0.36, 0.10, 0.57, 0.62, 0.52, 0.48,  2.0, -2.5,  14.0, "lit",  "trinitron_80s", False),
        ( 0.96, 0.28, 0.51, 0.52, 0.45, 0.44,  0.0,  4.0,  28.0, "dark", "dark_90s",      False),
        (-0.56, 0.62, 0.56, 0.56, 0.48, 0.46,  0.0, -2.0, -20.0, "dark", "classic_70s",   False),
        ( 0.32, 0.64, 0.57, 0.56, 0.48, 0.46,  0.0,  2.0,  12.0, "dark", "dark_90s",      False),
        # --- Tier 2: Mid-tower with crooked shoulders & Sony PVM HERO (#15)! ---
        (-0.84, 0.20, 1.10, 0.54, 0.46, 0.44,  3.0,  7.5, -19.0, "lit",  "classic_70s",   True),
        (-0.24, 0.14, 1.12, 0.56, 0.48, 0.46,  4.0, -5.0,  -6.0, "dark", "pvm",           False),
        # HERO DREAMING CRT (#15): iconic Sony PVM-1341 broadcast monitor pitched 27 deg up & 26 deg right!
        ( 0.40, 0.00, 1.03, 0.68, 0.58, 0.54, 27.0, -3.5, 26.0, "hero",  "pvm",           False),
        (-0.30, 0.64, 1.04, 0.50, 0.44, 0.42,  0.0,  3.0, -10.0, "dark", "trinitron_80s", False),
        # --- Tier 3: Asymmetrical leaning upper spire ---
        (-0.74, 0.24, 1.55, 0.48, 0.42, 0.40,  4.0, -8.0, -17.0, "dark", "classic_70s",   True),
        (-0.18, 0.24, 1.58, 0.52, 0.44, 0.42,  5.0,  4.0,   3.0, "dark", "pvm",           False),
        ( 0.22, 0.54, 1.53, 0.42, 0.36, 0.36,  6.0, -5.0,  22.0, "dark", "trinitron_80s", False),
        # --- Tier 4: Compact industrial cube monitors seated solidly on Tier 3 ---
        (-0.52, 0.26, 1.96, 0.44, 0.38, 0.38,  4.0, -6.5, -13.0, "lit",  "cctv_mini",     False),
        (-0.04, 0.32, 2.00, 0.40, 0.35, 0.36,  6.0,  6.5,  14.0, "dark", "cctv_mini",     False),
        # --- Tier 5: Tightly seated off-axis upper crown (fixed zero-overhang contact!) ---
        (-0.30, 0.29, 2.33, 0.38, 0.33, 0.33,  5.0, -3.5,  -7.0, "dark", "cctv_mini",     False),
        (-0.24, 0.31, 2.65, 0.32, 0.28, 0.28,  7.0,  4.0,   9.0, "lit",  "cctv_mini",     True),
    ]

    screens = []
    for idx, (x, dy, dz, w, h, d, pitch, roll, yaw, role, arch, ant) in enumerate(layout):
        loc = Vector((x, base_y + dy, STAGE_Z + dz))
        # Negate pitch so positive pitch_deg tilts front (-Y) upward (+Z)
        rot = Euler((math.radians(-pitch), math.radians(roll), math.radians(yaw)), "XYZ")
        info = build_crt_unit(idx, w, h, d, loc, rot, role, arch, col, mats, antenna=ant)
        screens.append(info)

    # Detailed vintage tape deck / VTR wedged cleanly under the front of the tilted Hero PVM
    bm_vcr = bmesh.new()
    vcr_rot = Euler((0.0, 0.0, math.radians(24.0)))
    add_beveled_box(bm_vcr, (0.42, base_y - 0.14, STAGE_Z + 1.10), (0.44, 0.26, 0.105), bevel_w=0.008, segments=2, rot=vcr_rot)
    # Tape cassette slot + front transport buttons on VTR deck
    vcr_m = Matrix.Translation((0.42, base_y - 0.14, STAGE_Z + 1.10)) @ vcr_rot.to_matrix().to_4x4()
    add_box(bm_vcr, vcr_m @ Vector((-0.07, -0.132, 0.014)), (0.18, 0.010, 0.036), rot=vcr_rot)
    for bi in range(4):
        add_box(bm_vcr, vcr_m @ Vector((0.08 + bi * 0.032, -0.134, -0.010)), (0.020, 0.012, 0.016), rot=vcr_rot)
    finalize_mesh("CRT_Hero_DeckProp", bm_vcr, mats["crt_trim"], col, smooth=False, uv_scale=2.0)

    # Layered power & BNC coax cables draping around flanks, rear inter-unit loops, and floor coils
    cable_paths = [
        # Outer left & right cascading leads onto dusty stage planks
        [Vector((-1.10, base_y + 0.55, STAGE_Z + 1.48)), Vector((-1.42, base_y + 0.40, STAGE_Z + 0.85)), Vector((-1.62, base_y + 0.08, STAGE_Z + 0.03)), Vector((-2.02, base_y - 0.52, STAGE_Z + 0.015)), Vector((-2.42, base_y - 0.98, STAGE_Z + 0.015))],
        [Vector((0.88, base_y + 0.58, STAGE_Z + 1.18)), Vector((1.28, base_y + 0.38, STAGE_Z + 0.62)), Vector((1.52, base_y + 0.02, STAGE_Z + 0.03)), Vector((1.88, base_y - 0.48, STAGE_Z + 0.015)), Vector((2.24, base_y - 0.82, STAGE_Z + 0.015))],
        [Vector((-0.38, base_y + 0.62, STAGE_Z + 2.30)), Vector((-0.78, base_y + 0.72, STAGE_Z + 1.55)), Vector((-1.25, base_y + 0.82, STAGE_Z + 0.65)), Vector((-1.55, base_y + 0.88, STAGE_Z + 0.015))],
        [Vector((1.25, base_y + 0.46, STAGE_Z + 0.48)), Vector((1.44, base_y + 0.30, STAGE_Z + 0.025)), Vector((1.65, base_y - 0.12, STAGE_Z + 0.015)), Vector((1.42, base_y - 0.76, STAGE_Z + 0.015))],
        # Additional side flank droops visible in Stage 3/4 silhouette
        [Vector((-0.62, base_y + 0.52, STAGE_Z + 2.55)), Vector((-0.96, base_y + 0.44, STAGE_Z + 1.82)), Vector((-1.32, base_y + 0.32, STAGE_Z + 1.02)), Vector((-1.52, base_y + 0.18, STAGE_Z + 0.02)), Vector((-1.82, base_y - 0.12, STAGE_Z + 0.015))],
        [Vector((0.56, base_y + 0.42, STAGE_Z + 1.38)), Vector((0.86, base_y + 0.48, STAGE_Z + 1.05)), Vector((1.22, base_y + 0.44, STAGE_Z + 0.72)), Vector((1.38, base_y + 0.22, STAGE_Z + 0.02)), Vector((1.15, base_y - 0.35, STAGE_Z + 0.015))],
        # Rear inter-monitor BNC jumper loops
        [Vector((-0.42, base_y + 0.56, STAGE_Z + 2.18)), Vector((-0.18, base_y + 0.66, STAGE_Z + 1.88)), Vector((0.08, base_y + 0.58, STAGE_Z + 2.12))],
        [Vector((-0.76, base_y + 0.52, STAGE_Z + 1.32)), Vector((-0.48, base_y + 0.62, STAGE_Z + 1.02)), Vector((-0.16, base_y + 0.54, STAGE_Z + 1.28))],
        # Loose power cord loops snaking on the stage planks left & right of base
        [Vector((-1.36, base_y - 0.08, STAGE_Z + 0.015)), Vector((-1.58, base_y - 0.42, STAGE_Z + 0.015)), Vector((-1.32, base_y - 0.78, STAGE_Z + 0.015)), Vector((-1.68, base_y - 1.02, STAGE_Z + 0.015))],
        [Vector((1.18, base_y - 0.04, STAGE_Z + 0.015)), Vector((1.48, base_y - 0.32, STAGE_Z + 0.015)), Vector((1.24, base_y - 0.68, STAGE_Z + 0.015)), Vector((1.62, base_y - 0.96, STAGE_Z + 0.015))],
    ]
    for i, pts in enumerate(cable_paths):
        add_cable_mesh(f"CRT_Cable_{i:02d}", pts, 0.010 if i < 6 else 0.008, col, mats["cable"])

    return screens


def setup_lighting_and_cameras(screens: list[dict], col) -> tuple[bpy.types.Object, bpy.types.Object, dict]:
    scene = bpy.context.scene
    world = scene.world
    if not world.use_nodes:
        world.use_nodes = True
    bg = next(n for n in world.node_tree.nodes if n.type == "BACKGROUND")
    # Pitch-dark abandoned theater interior; CRT screens are the primary light source
    bg.inputs[0].default_value = (0.004, 0.004, 0.0045, 1.0)
    bg.inputs[1].default_value = 0.25

    # Match an area light directly in front of each lit/hero screen so Cycles casts true Sugimoto architectural light!
    for s in screens:
        if s["role"] not in ("lit", "hero"):
            continue
        light_data = bpy.data.lights.new(f"Light_{s['name']}", type="AREA")
        light_data.shape = "RECTANGLE"
        light_data.size = s["width"] * 0.95
        light_data.size_y = s["height"] * 0.95
        light_data.energy = 190.0 if s["role"] == "hero" else 95.0
        light_data.color = (1.0, 0.985, 0.96) if s["role"] == "hero" else (0.97, 0.985, 1.0)
        if hasattr(light_data, "spread"):
            light_data.spread = math.radians(145.0)
        lobj = bpy.data.objects.new(f"Light_{s['name']}", light_data)
        link_obj(lobj, col)
        c = s["_zup_center"]
        n = s["_zup_normal"]
        lobj.location = c + n * 0.05
        # Area light emits along local -Z
        lobj.rotation_euler = n.to_track_quat("-Z", "Y").to_euler()

    # Subtle diffuse-only auditorium bounce fill (no glossy streak on stage planks!)
    bounce_data = bpy.data.lights.new("Light_SugimotoBounce", type="AREA")
    bounce_data.shape = "RECTANGLE"
    bounce_data.size = 3.2
    bounce_data.size_y = 2.4
    bounce_data.energy = 210.0
    bounce_data.color = (0.98, 0.975, 0.96)
    bounce = bpy.data.objects.new("Light_SugimotoBounce", bounce_data)
    link_obj(bounce, col)
    bounce.location = Vector((0.0, 2.2, 2.8))
    bounce.rotation_euler = (Vector((0.0, -6.5, 4.8)) - bounce.location).to_track_quat("-Z", "Y").to_euler()
    bounce.visible_camera = False
    bounce.visible_glossy = False

    def make_cam(name: str, loc: tuple[float, float, float], target: tuple[float, float, float], lens: float):
        cdata = bpy.data.cameras.new(name)
        cdata.lens = lens
        cdata.sensor_width = 36.0
        cdata.clip_start = 0.1
        cdata.clip_end = 120.0
        cobj = bpy.data.objects.new(name, cdata)
        link_obj(cobj, col)
        cobj.location = Vector(loc)
        cobj.rotation_euler = (Vector(target) - cobj.location).to_track_quat("-Z", "Y").to_euler()
        return cobj

    # Camera 1: Wide symmetrical Sugimoto Abandoned Theater framing
    cam_wide = make_cam("Camera_Wide_Sugimoto", (0.0, -11.4, 3.15), (0.0, 2.5, 3.45), lens=24.0)
    # Camera 2: Closer 3/4 stage angle showing tilted hero screen & its normal-vector escape space
    cam_close = make_cam("Camera_Stage_34", (-3.55, -3.55, 2.35), (0.45, 2.45, 2.75), lens=30.0)
    # Camera 3: Low raking-light floor detail shot inspecting both auditorium cracks and stage floorboards
    cam_floor = make_cam("Camera_Floor_Detail", (-2.65, -4.65, 1.52), (0.20, 1.45, 0.72), lens=35.0)
    scene.camera = cam_wide

    def cam_to_belfast(cobj, target):
        loc = cobj.location
        fwd = (Vector(target) - loc).normalized()
        return {
            "position": [round(loc.x, 6), round(loc.z, 6), round(-loc.y, 6)],
            "forward": [round(fwd.x, 6), round(fwd.z, 6), round(-fwd.y, 6)],
            "lens_mm": cobj.data.lens,
            "sensor_mm": cobj.data.sensor_width,
        }

    cam_meta = {
        "wide": cam_to_belfast(cam_wide, (0.0, 2.5, 3.45)),
        "stage_34": cam_to_belfast(cam_close, (0.45, 2.45, 2.75)),
        "floor_detail": cam_to_belfast(cam_floor, (0.20, 1.45, 0.72)),
    }
    return cam_wide, cam_close, cam_floor, cam_meta


def add_normal_guide(hero: dict, col) -> bpy.types.Object:
    """Visual-only normal vector ray & rings for verifying particle emission axis (excluded from GLB)."""
    bm = bmesh.new()
    c = hero["_zup_center"]
    n = hero["_zup_normal"]
    quat = n.to_track_quat("Z", "Y")
    # Thin ray cylinder + 3 spaced preview vortex rings along normal
    ray_len = 2.6
    m_ray = Matrix.Translation(c + n * (ray_len * 0.5)) @ quat.to_matrix().to_4x4()
    bmesh.ops.create_cone(bm, cap_ends=True, segments=10, radius1=0.012, radius2=0.006, depth=ray_len, matrix=m_ray)
    for dist, rad in [(0.55, 0.24), (1.35, 0.36), (2.20, 0.48)]:
        ring_c = c + n * dist
        segs = 24
        pts = []
        for k in range(segs):
            a = math.tau * k / segs
            pts.append(ring_c + quat @ Vector((math.cos(a) * rad, math.sin(a) * rad, 0.0)))
        for k in range(segs):
            p0, p1 = pts[k], pts[(k + 1) % segs]
            mid = (p0 + p1) * 0.5
            seg_dir = (p1 - p0).normalized()
            m_seg = Matrix.Translation(mid) @ seg_dir.to_track_quat("Z", "Y").to_matrix().to_4x4()
            bmesh.ops.create_cone(bm, cap_ends=True, segments=6, radius1=0.008, radius2=0.008, depth=(p1 - p0).length, matrix=m_seg)

    mat = create_monochrome_material("MAT_Debug_NormalGuide", 1.0, emission=14.0, emission_color=(0.85, 0.95, 1.0))
    return finalize_mesh("Debug_HeroNormalGuide", bm, mat, col, smooth=False)


def configure_render(scene) -> None:
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    try:
        prefs = bpy.context.preferences.addons["cycles"].preferences
        prefs.compute_device_type = "METAL"
        prefs.get_devices()
        if any(d.type == "METAL" for d in prefs.devices):
            for d in prefs.devices:
                d.use = d.type == "METAL"
            scene.cycles.device = "GPU"
    except Exception:
        scene.cycles.device = "CPU"
    scene.cycles.samples = 48
    try:
        scene.cycles.use_denoising = True
    except Exception:
        pass
    scene.render.resolution_x = 1280
    scene.render.resolution_y = 720
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    # High-contrast silver-gelatin filmic response
    try:
        scene.view_settings.view_transform = "AgX"
        scene.view_settings.look = "AgX - High Contrast"
    except Exception:
        scene.view_settings.view_transform = "Standard"
    scene.view_settings.exposure = 0.25


LIGHTMAP_RES = 2048
LIGHTMAP_MAX_RANGE = 32.0


def build_shared_lightmap_uvs(static_objs: list[bpy.types.Object], emissive_objs: list[bpy.types.Object]) -> None:
    """Create non-overlapping UV2 ('UVMap_Light') across all static meshes while preserving UVMap as render default."""
    for obj in static_objs + emissive_objs:
        mesh = obj.data
        if not mesh.uv_layers:
            mesh.uv_layers.new(name="UVMap")
        uv0 = mesh.uv_layers[0]
        uv0.name = "UVMap"
        uv0.active_render = True
        uv2 = mesh.uv_layers.get("UVMap_Light") or mesh.uv_layers.new(name="UVMap_Light")
        mesh.uv_layers.active = uv2

    # Unwrap large architectural meshes, beveled CRTs, and small rubble with tailored angle limits
    # so curved chamfers/knobs/rubble stay stitched as compact islands instead of exploding into slivers.
    rubble_objs = [o for o in static_objs if o.name == "Theater_Rubble"]
    crt_objs = [o for o in static_objs if o.name.startswith("CRT_")]
    arch_objs = [o for o in static_objs if o not in rubble_objs and o not in crt_objs]

    for group, angle_deg, margin in [
        (arch_objs, 66.0, 0.003),
        (crt_objs, 78.0, 0.002),
        (rubble_objs, 89.0, 0.002),
    ]:
        if not group:
            continue
        bpy.ops.object.select_all(action="DESELECT")
        for obj in group:
            obj.select_set(True)
        bpy.context.view_layer.objects.active = group[0]
        bpy.ops.object.mode_set(mode="EDIT")
        bpy.ops.mesh.select_all(action="SELECT")
        bpy.ops.uv.smart_project(angle_limit=math.radians(angle_deg), island_margin=margin, scale_to_bounds=False)
        bpy.ops.object.mode_set(mode="OBJECT")

    # Pack all static meshes together into one tight shared [0, 1]^2 atlas (~6 px gap at 2048^2)
    bpy.ops.object.select_all(action="DESELECT")
    for obj in static_objs:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = static_objs[0]
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.pack_islands(margin=0.003, rotate=True, scale=True)
    bpy.ops.object.mode_set(mode="OBJECT")

    # Zero-out emissive screens' UV2 (they render purely self-lit, not lightmapped)
    for obj in emissive_objs:
        uv2 = obj.data.uv_layers["UVMap_Light"]
        for loop_uv in uv2.data:
            loop_uv.uv = (0.0, 0.0)


def bake_static_lightmap(
    arch_and_crt_objs: list[bpy.types.Object],
    floor_objs: list[bpy.types.Object],
    mats: dict[str, bpy.types.Material],
) -> dict:
    """Bake 2048^2 HDR Cycles lightmap:
    - Pass 1 (walls/arch/rubble/CRT cabinets): DIFFUSE direct+indirect+color (captures procedural plaster albedo * GI).
    - Pass 2 (Stage_Floor & Auditorium_Floor): DIFFUSE direct+indirect ONLY (pure irradiance for multiplying tiled PNG albedo).
    Encode to sqrt-RGBM 8-bit RGBA PNG (zero shadow banding, HDR headroom up to LIGHTMAP_MAX_RANGE).
    """
    scene = bpy.context.scene
    bake_img = bpy.data.images.new("BakedLightmapFloat", width=LIGHTMAP_RES, height=LIGHTMAP_RES, alpha=False, float_buffer=True)
    bake_img.colorspace_settings.name = "Linear Rec.709" if "Linear Rec.709" in [i.identifier for i in bake_img.colorspace_settings.bl_rna.properties["name"].enum_items] else "Non-Color"

    # Attach an unselected target Image Texture node (pointing to bake_img) to every receiver material
    bake_nodes = []
    receiver_mats = set()
    for obj in arch_and_crt_objs + floor_objs:
        for mat in obj.data.materials:
            if mat is not None:
                receiver_mats.add(mat)
    for mat in receiver_mats:
        nt = mat.node_tree
        for n in nt.nodes:
            n.select = False
        img_node = nt.nodes.new("ShaderNodeTexImage")
        img_node.image = bake_img
        img_node.select = True
        nt.nodes.active = img_node
        bake_nodes.append((nt, img_node))

    prev_samples = scene.cycles.samples
    scene.cycles.samples = 64
    scene.render.bake.margin = 4
    scene.render.bake.margin_type = "EXTEND"
    scene.render.bake.use_selected_to_active = False

    # Pass 1: Non-floor static geometry (albedo * direct + indirect GI)
    bpy.ops.object.select_all(action="DESELECT")
    for obj in arch_and_crt_objs:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = arch_and_crt_objs[0]
    scene.render.bake.use_clear = True
    scene.render.bake.use_pass_direct = True
    scene.render.bake.use_pass_indirect = True
    scene.render.bake.use_pass_color = True
    bpy.ops.object.bake(type="DIFFUSE")

    # Pass 2: Floors only -> pure irradiance (color=False) with high-freq normal map muted so baked irradiance stays alias-free
    muted_links = []
    for key in ("floor", "stage_floor"):
        nt = mats[key].node_tree
        bsdf = next(n for n in nt.nodes if n.type == "BSDF_PRINCIPLED")
        norm_in = bsdf.inputs["Normal"]
        for link in list(norm_in.links):
            muted_links.append((nt, link.from_socket, norm_in))
            nt.links.remove(link)

    bpy.ops.object.select_all(action="DESELECT")
    for obj in floor_objs:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = floor_objs[0]
    scene.render.bake.use_clear = False
    scene.render.bake.use_pass_direct = True
    scene.render.bake.use_pass_indirect = True
    scene.render.bake.use_pass_color = False
    bpy.ops.object.bake(type="DIFFUSE")

    # Restore floor normal links and remove temporary bake target nodes
    for nt, from_sock, to_sock in muted_links:
        nt.links.new(from_sock, to_sock)
    for nt, img_node in bake_nodes:
        nt.nodes.remove(img_node)
    scene.cycles.samples = prev_samples

    # Read raw linear HDR float pixels
    raw = np.empty(LIGHTMAP_RES * LIGHTMAP_RES * 4, dtype=np.float32)
    bake_img.pixels.foreach_get(raw)
    lin_rgb = np.maximum(raw.reshape(LIGHTMAP_RES, LIGHTMAP_RES, 4)[..., :3], 0.0)
    peak = float(lin_rgb.max())
    p99 = float(np.percentile(lin_rgb, 99.5))

    # Encode sqrt-RGBM into 8-bit RGBA PNG (decode in WGSL: c = tex.rgb * tex.a; linear = c * c * max_range)
    scaled = np.sqrt(np.clip(lin_rgb / LIGHTMAP_MAX_RANGE, 0.0, 1.0))
    m = np.max(scaled, axis=-1)
    m = np.ceil(np.clip(m, 1e-6, 1.0) * 255.0) / 255.0
    rgb_m = np.clip(scaled / m[..., None], 0.0, 1.0)
    rgbm = np.concatenate([rgb_m, m[..., None]], axis=-1)

    rgbm_path = PUBLIC / "lightmap_rgbm.png"
    prev_color_mode = scene.render.image_settings.color_mode
    scene.render.image_settings.color_mode = "RGBA"
    out_img = bpy.data.images.new("Lightmap_RGBM", width=LIGHTMAP_RES, height=LIGHTMAP_RES, alpha=True, float_buffer=False)
    out_img.colorspace_settings.name = "Non-Color"
    out_img.pixels.foreach_set(np.ascontiguousarray(rgbm, dtype=np.float32).ravel())
    out_img.update()
    out_img.filepath_raw = str(rgbm_path)
    out_img.file_format = "PNG"
    out_img.save()
    scene.render.image_settings.color_mode = prev_color_mode

    # Verify saved PNG actually retained all 4 RGBA channels (M exponent lives in Alpha!)
    chk = bpy.data.images.load(str(rgbm_path), check_existing=False)
    chk.colorspace_settings.name = "Non-Color"
    chk_buf = np.empty(LIGHTMAP_RES * LIGHTMAP_RES * 4, dtype=np.float32)
    chk.pixels.foreach_get(chk_buf)
    assert chk.channels == 4 and float(chk_buf[3::4].std()) > 1e-3, "lightmap_rgbm.png lost Alpha/M channel on save!"
    bpy.data.images.remove(chk)

    # Save human-inspectable tone-mapped atlas preview (ACES-like curve)
    tm = (lin_rgb * (2.51 * lin_rgb + 0.03)) / (lin_rgb * (2.43 * lin_rgb + 0.59) + 0.14)
    _save_png_image("Lightmap_Preview", np.clip(tm, 0.0, 1.0), ASSETS / "lightmap_preview.png", non_color=False)

    # Remove temporary float bake image from blend so .blend stays compact
    bpy.data.images.remove(bake_img)
    return {
        "file": "lightmap_rgbm.png",
        "resolution": [LIGHTMAP_RES, LIGHTMAP_RES],
        "uv_set": 1,
        "encoding": "sqrt_rgbm",
        "max_range": LIGHTMAP_MAX_RANGE,
        "decode": "let c = tex.rgb * tex.a; let linear = c * c * max_range;",
        "floor_mode": "irradiance_only (multiply by base_color)",
        "other_mode": "albedo_times_irradiance (base_color is white)",
        "baked_peak": round(peak, 4),
        "baked_p995": round(p99, 4),
    }


def render_baked_verification(
    arch_and_crt_objs: list[bpy.types.Object],
    floor_objs: list[bpy.types.Object],
    floor_tex: dict[str, dict[str, bpy.types.Image]],
    cam_wide,
    cam_close,
    col_lights,
) -> None:
    """Render unlit playback using ONLY lightmap_rgbm.png + floor albedo (ZERO scene lights) to verify exact parity."""
    scene = bpy.context.scene
    rgbm_img = bpy.data.images.load(str(PUBLIC / "lightmap_rgbm.png"))
    rgbm_img.colorspace_settings.name = "Non-Color"

    def make_unlit_lm_mat(name: str, albedo_img=None):
        mat = bpy.data.materials.new(name)
        if not mat.use_nodes:
            mat.use_nodes = True
        nt = mat.node_tree
        nt.nodes.clear()
        out = nt.nodes.new("ShaderNodeOutputMaterial")
        emit = nt.nodes.new("ShaderNodeEmission")
        emit.inputs["Strength"].default_value = 1.0
        uv2 = nt.nodes.new("ShaderNodeUVMap")
        uv2.uv_map = "UVMap_Light"
        tex = nt.nodes.new("ShaderNodeTexImage")
        tex.image = rgbm_img
        nt.links.new(uv2.outputs["UV"], tex.inputs["Vector"])

        # Decode sqrt-RGBM: c = rgb * a; linear = c * c * LIGHTMAP_MAX_RANGE
        mul_a = nt.nodes.new("ShaderNodeVectorMath")
        mul_a.operation = "SCALE"
        nt.links.new(tex.outputs["Color"], mul_a.inputs[0])
        nt.links.new(tex.outputs["Alpha"], mul_a.inputs["Scale"])

        sq = nt.nodes.new("ShaderNodeVectorMath")
        sq.operation = "MULTIPLY"
        nt.links.new(mul_a.outputs["Vector"], sq.inputs[0])
        nt.links.new(mul_a.outputs["Vector"], sq.inputs[1])

        scale_max = nt.nodes.new("ShaderNodeVectorMath")
        scale_max.operation = "SCALE"
        scale_max.inputs["Scale"].default_value = LIGHTMAP_MAX_RANGE
        nt.links.new(sq.outputs["Vector"], scale_max.inputs[0])

        final_sock = scale_max.outputs["Vector"]
        if albedo_img is not None:
            uv0 = nt.nodes.new("ShaderNodeUVMap")
            uv0.uv_map = "UVMap"
            alb = nt.nodes.new("ShaderNodeTexImage")
            alb.image = albedo_img
            nt.links.new(uv0.outputs["UV"], alb.inputs["Vector"])
            mul_alb = nt.nodes.new("ShaderNodeVectorMath")
            mul_alb.operation = "MULTIPLY"
            nt.links.new(final_sock, mul_alb.inputs[0])
            nt.links.new(alb.outputs["Color"], mul_alb.inputs[1])
            final_sock = mul_alb.outputs["Vector"]

        nt.links.new(final_sock, emit.inputs["Color"])
        nt.links.new(emit.outputs["Emission"], out.inputs["Surface"])
        return mat

    mat_arch = make_unlit_lm_mat("MAT_Verify_ArchLM")
    mat_stage = make_unlit_lm_mat("MAT_Verify_StageLM", floor_tex["stage"]["albedo"])
    mat_aud = make_unlit_lm_mat("MAT_Verify_AudLM", floor_tex["auditorium"]["albedo"])

    # Hide all scene lights & zero world so ONLY the baked lightmap + emissive screens contribute!
    for o in col_lights.objects:
        if o.type == "LIGHT":
            o.hide_render = True
    bg = next(n for n in scene.world.node_tree.nodes if n.type == "BACKGROUND")
    bg.inputs[1].default_value = 0.0

    for obj in arch_and_crt_objs:
        obj.data.materials.clear()
        obj.data.materials.append(mat_arch)
    for obj in floor_objs:
        obj.data.materials.clear()
        obj.data.materials.append(mat_stage if obj.name == "Stage_Floor" else mat_aud)

    scene.cycles.samples = 16
    scene.camera = cam_wide
    scene.render.filepath = str(ASSETS / "preview_baked_wide.png")
    bpy.ops.render.render(write_still=True)

    scene.camera = cam_close
    scene.render.filepath = str(ASSETS / "preview_baked_stage_34.png")
    bpy.ops.render.render(write_still=True)

    # Tight Hero Close-up inspecting the 5 CRT archetypes' bevels, squircle bezels, PVM handles, dials & antennas
    cam_hero_data = bpy.data.cameras.new("Camera_Hero_Verify")
    cam_hero_data.lens = 45.0
    cam_hero = bpy.data.objects.new("Camera_Hero_Verify", cam_hero_data)
    col_lights.objects.link(cam_hero)
    cam_hero.location = Vector((-1.65, -0.35, 2.38))
    cam_hero.rotation_euler = (Vector((0.05, 2.45, 2.38)) - cam_hero.location).to_track_quat("-Z", "Y").to_euler()
    scene.camera = cam_hero
    scene.render.filepath = str(ASSETS / "preview_baked_hero.png")
    bpy.ops.render.render(write_still=True)


def validate_outputs(screens: list[dict], glb_path: Path, lm_meta: dict) -> None:
    heroes = [s for s in screens if s["role"] == "hero"]
    lits = [s for s in screens if s["role"] == "lit"]
    darks = [s for s in screens if s["role"] == "dark"]
    assert len(heroes) == 1 and heroes[0]["id"] == 15, f"Expected sole hero CRT #15, got {heroes}"
    assert len(lits) == 5, f"scene.rs expects exactly 5 static lit CRTs (+1 hero = 6), got {len(lits)}"
    assert len(darks) >= 12, f"Expected >=12 dark screens, got {len(darks)}"
    archetypes = {s["archetype"] for s in screens}
    assert archetypes == {"pvm", "classic_70s", "trinitron_80s", "dark_90s", "cctv_mini"}, f"Missing CRT archetypes: {archetypes}"

    for s in screens:
        n = Vector(s["normal"])
        r = Vector(s["right"])
        u = Vector(s["up"])
        assert abs(n.length - 1.0) < 1e-4, f"Non-unit normal on screen {s['id']}"
        assert abs(r.length - 1.0) < 1e-4, f"Non-unit right on screen {s['id']}"
        assert abs(u.length - 1.0) < 1e-4, f"Non-unit up on screen {s['id']}"
        assert abs(n.dot(r)) < 1e-4 and abs(n.dot(u)) < 1e-4 and abs(r.dot(u)) < 1e-4
        # Belfast Y-up: right x up should align with +normal (front of glass faces +Z toward camera)
        assert r.cross(u).dot(n) > 0.99, f"Left-handed screen basis on screen {s['id']}"

    hn = Vector(heroes[0]["normal"])
    # Belfast Y-up: camera is at +Z looking -Z, stage right is +X, up is +Y
    assert hn.x > 0.25 and hn.y > 0.30 and hn.z > 0.50, f"Hero normal {hn} should aim forward-right-up"

    raw = glb_path.read_bytes()
    assert raw[:4] == b"glTF", "Invalid GLB magic"
    json_len = struct.unpack("<I", raw[12:16])[0]
    gltf_doc = json.loads(raw[20 : 20 + json_len].decode("utf-8"))
    assert not gltf_doc.get("extensionsRequired"), f"Unexpected required extensions: {gltf_doc.get('extensionsRequired')}"
    for m in gltf_doc.get("materials", []):
        assert m.get("alphaMode", "OPAQUE") == "OPAQUE", f"Non-opaque material: {m.get('name')}"
    floor_mats = {m["name"]: m for m in gltf_doc.get("materials", []) if m.get("name") in ("MAT_Stage_Floor", "MAT_Auditorium_Floor")}
    assert len(floor_mats) == 2, f"Missing floor materials in GLB: {list(floor_mats)}"
    for mname, m in floor_mats.items():
        assert "normalTexture" in m, f"{mname} missing normalTexture in GLB"
    assert len(gltf_doc.get("images", [])) >= 4, "Expected embedded floor albedo/normal PNG images in GLB"
    for mesh in gltf_doc.get("meshes", []):
        for prim in mesh.get("primitives", []):
            attrs = prim.get("attributes", {})
            assert "POSITION" in attrs and "NORMAL" in attrs and "TEXCOORD_0" in attrs and "TEXCOORD_1" in attrs, (
                f"Mesh {mesh.get('name')} missing required attributes: {list(attrs)}"
            )
    lm_path = PUBLIC / lm_meta["file"]
    assert lm_path.exists() and lm_path.stat().st_size > 100_000, "Baked lightmap PNG missing or suspiciously small"
    assert lm_meta["baked_peak"] > 0.5, f"Baked lightmap peak too low: {lm_meta['baked_peak']}"


def main() -> None:
    clear_scene()
    rng = random.Random(201501)
    col_theater = make_collection("Theater")
    col_tower = make_collection("CRT_Tower")
    col_stage_rig = make_collection("Lighting_And_Cameras")
    col_debug = make_collection("Debug_Guides")

    floor_tex = generate_floor_textures(res=1024)
    mats = build_materials(floor_tex)
    build_theater(col_theater, mats, floor_tex, rng)
    screens = build_crt_tower(col_tower, mats)
    cam_wide, cam_close, cam_floor, cam_meta = setup_lighting_and_cameras(screens, col_stage_rig)

    hero = next(s for s in screens if s["role"] == "hero")
    guide_obj = add_normal_guide(hero, col_debug)
    guide_obj.hide_render = True
    guide_obj.hide_viewport = True

    configure_render(bpy.context.scene)

    # Partition meshes into static lightmap receivers (floors vs arch/CRT) and self-lit emissive screens
    all_scene_meshes = [o for c in (col_theater, col_tower) for o in c.objects if o.type == "MESH"]
    emissive_objs = [o for o in all_scene_meshes if o.name.endswith("_lit") or o.name.endswith("_hero")]
    floor_objs = [o for o in all_scene_meshes if o.name in ("Stage_Floor", "Auditorium_Floor")]
    arch_and_crt_objs = [o for o in all_scene_meshes if o not in emissive_objs and o not in floor_objs]

    # Build shared UV2 atlas ('UVMap_Light') and bake 2048^2 HDR Cycles lightmap
    build_shared_lightmap_uvs(arch_and_crt_objs + floor_objs, emissive_objs)
    lm_meta = bake_static_lightmap(arch_and_crt_objs, floor_objs, mats)

    # Export clean GLB containing Theater + CRT_Tower (with TEXCOORD_0 + TEXCOORD_1 and applied Displace modifiers!)
    bpy.ops.object.select_all(action="DESELECT")
    for obj in all_scene_meshes:
        obj.select_set(True)
    glb_path = PUBLIC / "abandoned_theater.glb"
    bpy.ops.export_scene.gltf(
        filepath=str(glb_path),
        export_format="GLB",
        use_selection=True,
        export_yup=True,
        export_apply=True,
        export_animations=False,
        export_texcoords=True,
        export_normals=True,
        export_materials="EXPORT",
    )

    # Export Belfast Y-up screen, camera, and lightmap metadata JSON
    export_screens = [{k: v for k, v in s.items() if not k.startswith("_")} for s in screens]
    payload = {
        "version": 2,
        "coordinates": "belfast y-up (x, z_blender, -y_blender)",
        "stage_y": STAGE_Z,
        "lightmap": lm_meta,
        "cameras": cam_meta,
        "screens": export_screens,
    }
    json_path = PUBLIC / "crt_screens.json"
    json_path.write_text(json.dumps(payload, indent=2) + "\n")

    validate_outputs(export_screens, glb_path, lm_meta)

    # Save clean editable .blend BEFORE swapping to temporary unlit verification materials
    bpy.context.preferences.filepaths.save_version = 0
    blend_path = ASSETS / "abandoned_theater.blend"
    bpy.ops.wm.save_as_mainfile(filepath=str(blend_path))

    # Render unlit lightmap playback verification shots (ZERO scene lights!)
    render_baked_verification(arch_and_crt_objs, floor_objs, floor_tex, cam_wide, cam_close, col_stage_rig)

    depsgraph = bpy.context.evaluated_depsgraph_get()
    tri_count = sum(len(o.evaluated_get(depsgraph).data.polygons) for o in all_scene_meshes)
    print(f"Built Abandoned Theater + {len(screens)} CRTs ({tri_count} evaluated polygons)")
    print(f"Baked lightmap: {PUBLIC / lm_meta['file']} ({(PUBLIC / lm_meta['file']).stat().st_size // 1024} KB), peak={lm_meta['baked_peak']}, p99.5={lm_meta['baked_p995']}")
    print(f"Saved: {blend_path}, {glb_path} ({glb_path.stat().st_size // 1024} KB), {json_path}")


if __name__ == "__main__":
    main()
