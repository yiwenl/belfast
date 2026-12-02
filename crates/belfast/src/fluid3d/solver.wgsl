struct Splat {
    position_radius: vec4<f32>,
    velocity_density: vec4<f32>,
};
struct Params {
    grid: vec4<f32>, // resolution, dt, velocity retention, density retention
    solver: vec4<f32>, // splat count, pressure retention, vorticity, unused
    splats: array<Splat, 32>,
};
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> field_in: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> field_out: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> pressure_in: array<f32>;
@group(0) @binding(4) var<storage, read_write> pressure_out: array<f32>;
@group(0) @binding(5) var<storage, read_write> divergence: array<f32>;
@group(0) @binding(6) var<storage, read_write> curls: array<vec4<f32>>;

const DX = vec3<i32>(1, 0, 0);
const DY = vec3<i32>(0, 1, 0);
const DZ = vec3<i32>(0, 0, 1);

fn index(p: vec3<i32>) -> u32 {
    let n = u32(params.grid.x);
    let cell = vec3<u32>(clamp(p, vec3(0), vec3(i32(n) - 1)));
    return cell.x + n * (cell.y + n * cell.z);
}

fn sample_field(position: vec3<f32>) -> vec4<f32> {
    let p = clamp(position, vec3(0.0), vec3(params.grid.x - 1.0));
    let lo = vec3<i32>(floor(p));
    let f = fract(p);
    let a = mix(field_in[index(lo)], field_in[index(lo + DX)], f.x);
    let b = mix(field_in[index(lo + DY)], field_in[index(lo + DX + DY)], f.x);
    let c = mix(field_in[index(lo + DZ)], field_in[index(lo + DX + DZ)], f.x);
    let d = mix(field_in[index(lo + DY + DZ)], field_in[index(lo + DX + DY + DZ)], f.x);
    return mix(mix(a, b, f.y), mix(c, d, f.y), f.z);
}

fn velocity(p: vec3<i32>) -> vec3<f32> {
    return field_in[index(p)].xyz;
}

fn bounded_cell(cell: vec4<f32>) -> vec4<f32> {
    return vec4(clamp(cell.xyz, vec3(-20.0), vec3(20.0)), clamp(cell.w, 0.0, 2.0));
}

@compute @workgroup_size(4, 4, 4)
fn advect(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id >= vec3<u32>(u32(params.grid.x))) { return; }
    let p = vec3<i32>(id);
    let uvw = (vec3<f32>(id) + 0.5) / params.grid.x;
    var cell = sample_field(vec3<f32>(id) - velocity(p) * params.grid.y * params.grid.x);
    cell *= vec4(params.grid.zzz, params.grid.w);
    for (var i = 0u; i < u32(params.solver.x); i += 1u) {
        let splat = params.splats[i];
        let t = max(0.0, 1.0 - distance(uvw, splat.position_radius.xyz) / splat.position_radius.w);
        cell += splat.velocity_density * (t * t * t);
    }
    field_out[index(p)] = bounded_cell(cell);
}

@compute @workgroup_size(4, 4, 4)
fn curl_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id >= vec3<u32>(u32(params.grid.x))) { return; }
    let p = vec3<i32>(id);
    let dx = velocity(p + DX) - velocity(p - DX);
    let dy = velocity(p + DY) - velocity(p - DY);
    let dz = velocity(p + DZ) - velocity(p - DZ);
    let curl = vec3(dy.z - dz.y, dz.x - dx.z, dx.y - dy.x) * (0.5 * params.grid.x);
    curls[index(p)] = vec4(curl, length(curl));
}

@compute @workgroup_size(4, 4, 4)
fn confine(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id >= vec3<u32>(u32(params.grid.x))) { return; }
    let p = vec3<i32>(id);
    let gradient = vec3(
        curls[index(p + DX)].w - curls[index(p - DX)].w,
        curls[index(p + DY)].w - curls[index(p - DY)].w,
        curls[index(p + DZ)].w - curls[index(p - DZ)].w,
    );
    let normal = gradient / max(length(gradient), 0.00001);
    // The cell width scales confinement, so its coefficient stays useful across resolutions.
    let force = cross(normal, curls[index(p)].xyz) * (params.solver.z / params.grid.x);
    let cell = field_in[index(p)];
    field_out[index(p)] = bounded_cell(vec4(cell.xyz + force * params.grid.y, cell.w));
}

@compute @workgroup_size(4, 4, 4)
fn divergence_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id >= vec3<u32>(u32(params.grid.x))) { return; }
    let p = vec3<i32>(id);
    divergence[index(p)] = 0.5 * params.grid.x * (
        velocity(p + DX).x - velocity(p - DX).x
        + velocity(p + DY).y - velocity(p - DY).y
        + velocity(p + DZ).z - velocity(p - DZ).z
    );
}

@compute @workgroup_size(4, 4, 4)
fn warm_pressure(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id >= vec3<u32>(u32(params.grid.x))) { return; }
    let cell = index(vec3<i32>(id));
    pressure_out[cell] = pressure_in[cell] * params.solver.y;
}

@compute @workgroup_size(4, 4, 4)
fn jacobi(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id >= vec3<u32>(u32(params.grid.x))) { return; }
    let p = vec3<i32>(id);
    let sum = pressure_in[index(p - DX)] + pressure_in[index(p + DX)]
        + pressure_in[index(p - DY)] + pressure_in[index(p + DY)]
        + pressure_in[index(p - DZ)] + pressure_in[index(p + DZ)];
    pressure_out[index(p)] = (sum - divergence[index(p)] / (params.grid.x * params.grid.x)) / 6.0;
}

@compute @workgroup_size(4, 4, 4)
fn project(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id >= vec3<u32>(u32(params.grid.x))) { return; }
    let p = vec3<i32>(id);
    let gradient = vec3(
        pressure_in[index(p + DX)] - pressure_in[index(p - DX)],
        pressure_in[index(p + DY)] - pressure_in[index(p - DY)],
        pressure_in[index(p + DZ)] - pressure_in[index(p - DZ)],
    ) * (0.5 * params.grid.x);
    let cell = field_in[index(p)];
    field_out[index(p)] = bounded_cell(vec4(cell.xyz - gradient, cell.w));
}
