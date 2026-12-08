// Kernels of the f32 V-cycle. Vectors hold 3 values for each node. A projector is a row-major
// 3x3 block for each node. Each entry point uses only some of the bindings.

struct Params {
    a: f32,
    b: f32,
    n: u32,
    m: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> projectors: array<f32>;
@group(0) @binding(2) var<storage, read> offsets: array<u32>;
@group(0) @binding(3) var<storage, read> columns: array<u32>;
@group(0) @binding(4) var<storage, read> values: array<f32>;
@group(0) @binding(5) var<storage, read> indices: array<u32>;
@group(0) @binding(6) var<storage, read> inverses: array<f32>;
@group(0) @binding(7) var<storage, read> x: array<f32>;
@group(0) @binding(8) var<storage, read> t: array<f32>;
@group(0) @binding(9) var<storage, read_write> y: array<f32>;
@group(0) @binding(10) var<storage, read_write> w: array<f32>;

var<workgroup> partial: array<f32, 256>;

fn project(node: u32, v: vec3<f32>) -> vec3<f32> {
    let p = 9u * node;
    return vec3<f32>(
        projectors[p] * v.x + projectors[p + 1u] * v.y + projectors[p + 2u] * v.z,
        projectors[p + 3u] * v.x + projectors[p + 4u] * v.y + projectors[p + 5u] * v.z,
        projectors[p + 6u] * v.x + projectors[p + 7u] * v.y + projectors[p + 8u] * v.z,
    );
}

fn load_x(node: u32) -> vec3<f32> {
    return vec3<f32>(x[3u * node], x[3u * node + 1u], x[3u * node + 2u]);
}

fn load_y(node: u32) -> vec3<f32> {
    return vec3<f32>(y[3u * node], y[3u * node + 1u], y[3u * node + 2u]);
}

fn store_y(node: u32, v: vec3<f32>) {
    y[3u * node] = v.x;
    y[3u * node + 1u] = v.y;
    y[3u * node + 2u] = v.z;
}

/// x - a t, with a = 0 for x alone.
fn residual(node: u32) -> vec3<f32> {
    let b = load_x(node);
    let ax = vec3<f32>(t[3u * node], t[3u * node + 1u], t[3u * node + 2u]);
    return select(b - params.a * ax, b, params.a == 0.0);
}

/// y = A x for the BSR matrix with n block rows.
@compute @workgroup_size(64)
fn mat_vec(@builtin(global_invocation_id) id: vec3<u32>) {
    let row = id.x;
    if row >= params.n {
        return;
    }
    var sum = vec3<f32>(0.0);
    for (var block = offsets[row]; block < offsets[row + 1u]; block++) {
        let v = load_x(columns[block]);
        let k = 9u * block;
        sum += vec3<f32>(
            values[k] * v.x + values[k + 1u] * v.y + values[k + 2u] * v.z,
            values[k + 3u] * v.x + values[k + 4u] * v.y + values[k + 5u] * v.z,
            values[k + 6u] * v.x + values[k + 7u] * v.y + values[k + 8u] * v.z,
        );
    }
    store_y(row, sum);
}

/// y = P M⁻¹ (x - a t). `indices` holds (block start, block size, row in the block, inverse
/// offset) for each node, then the nodes of the blocks.
@compute @workgroup_size(64)
fn jacobi(@builtin(global_invocation_id) id: vec3<u32>) {
    let node = id.x;
    if node >= params.n {
        return;
    }
    let start = indices[4u * node];
    let size = indices[4u * node + 1u];
    let row = indices[4u * node + 2u];
    let width = 3u * size;
    let first = indices[4u * node + 3u] + 3u * width * row;
    var sum = vec3<f32>(0.0);
    for (var column = 0u; column < size; column++) {
        let r = residual(indices[4u * params.n + start + column]);
        let k = first + 3u * column;
        sum += vec3<f32>(
            dot(vec3<f32>(inverses[k], inverses[k + 1u], inverses[k + 2u]), r),
            dot(vec3<f32>(inverses[k + width], inverses[k + width + 1u], inverses[k + width + 2u]), r),
            dot(vec3<f32>(inverses[k + 2u * width], inverses[k + 2u * width + 1u], inverses[k + 2u * width + 2u]), r),
        );
    }
    store_y(node, project(node, sum));
}

/// Chebyshev step: y = a y + b x, w = P (w + y), with a = 0 for y = b x.
@compute @workgroup_size(64)
fn chebyshev(@builtin(global_invocation_id) id: vec3<u32>) {
    let node = id.x;
    if node >= params.n {
        return;
    }
    let scaled = params.b * load_x(node);
    let direction = select(params.a * load_y(node) + scaled, scaled, params.a == 0.0);
    store_y(node, direction);
    let s = 3u * node;
    let v = project(node, vec3<f32>(w[s], w[s + 1u], w[s + 2u]) + direction);
    w[s] = v.x;
    w[s + 1u] = v.y;
    w[s + 2u] = v.z;
}

/// y = P (a y + b x), with a = 0 for y = P b x.
@compute @workgroup_size(64)
fn axpby(@builtin(global_invocation_id) id: vec3<u32>) {
    let node = id.x;
    if node >= params.n {
        return;
    }
    let scaled = params.b * load_x(node);
    store_y(node, project(node, select(params.a * load_y(node) + scaled, scaled, params.a == 0.0)));
}

/// y[group] = the sum of x t over the 256 values of the workgroup.
@compute @workgroup_size(256)
fn dots(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(workgroup_id) group: vec3<u32>,
) {
    var value = 0.0;
    if id.x < params.n {
        value = x[id.x] * t[id.x];
    }
    partial[local.x] = value;
    workgroupBarrier();
    for (var stride = 128u; stride > 0u; stride >>= 1u) {
        if local.x < stride {
            partial[local.x] += partial[local.x + stride];
        }
        workgroupBarrier();
    }
    if local.x == 0u {
        y[group.x] = partial[0];
    }
}

/// Coarse value y = P_c (P_c r_c + 0.5 Σ P_m r_m) of the fine residual r = x - a t for the n
/// corner nodes. `indices` holds the mid-node offsets of the corners, then the mid nodes.
@compute @workgroup_size(64)
fn restriction(@builtin(global_invocation_id) id: vec3<u32>) {
    let corner = id.x;
    if corner >= params.n {
        return;
    }
    var sum = project(corner, residual(corner));
    for (var k = indices[corner]; k < indices[corner + 1u]; k++) {
        let mid = indices[params.n + 1u + k];
        sum += 0.5 * project(mid, residual(mid));
    }
    store_y(corner, project(corner, sum));
}

/// y += the prolongation of the coarse vector x for the n fine nodes. The first m nodes are the
/// corners. `indices` holds the 2 corners of each mid node.
@compute @workgroup_size(64)
fn prolongation(@builtin(global_invocation_id) id: vec3<u32>) {
    let node = id.x;
    if node >= params.n {
        return;
    }
    var v: vec3<f32>;
    if node < params.m {
        v = project(node, project(node, load_x(node)));
    } else {
        let edge = 2u * (node - params.m);
        let a = indices[edge];
        let b = indices[edge + 1u];
        v = project(node, 0.5 * (project(a, load_x(a)) + project(b, load_x(b))));
    }
    store_y(node, load_y(node) + v);
}
