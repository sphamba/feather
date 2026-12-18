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
@group(0) @binding(11) var<storage, read> scalars: array<f32>;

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

/// y[m] = x t over all n values, in one workgroup.
@compute @workgroup_size(256)
fn dot_scalar(@builtin(local_invocation_id) local: vec3<u32>) {
    var value = 0.0;
    for (var i = local.x; i < params.n; i += 256u) {
        value += x[i] * t[i];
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
        y[params.m] = partial[0];
    }
}

/// CG update with alpha = r z / p A p: w += alpha x, y = P (y - alpha t). `scalars` holds r z at
/// m and p A p at 2. Alpha is 0 if the CG has stopped.
@compute @workgroup_size(64)
fn cg_solution(@builtin(global_invocation_id) id: vec3<u32>) {
    let node = id.x;
    if node >= params.n {
        return;
    }
    let rz = scalars[params.m];
    let curvature = scalars[2];
    let alpha = select(0.0, rz / curvature, rz > 0.0 && curvature > 0.0);
    let s = 3u * node;
    let v = load_x(node);
    w[s] += alpha * v.x;
    w[s + 1u] += alpha * v.y;
    w[s + 2u] += alpha * v.z;
    let q = vec3<f32>(t[s], t[s + 1u], t[s + 2u]);
    store_y(node, project(node, load_y(node) - alpha * q));
}

/// CG direction y = x + beta y, with beta = (the new r z at 1 - m - a z r_old at 3) over the old
/// r z at m. a = 1 gives the flexible CG.
@compute @workgroup_size(64)
fn cg_direction(@builtin(global_invocation_id) id: vec3<u32>) {
    let node = id.x;
    if node >= params.n {
        return;
    }
    let previous = scalars[params.m];
    let next = scalars[1u - params.m];
    let numerator = select(next, next - params.a * scalars[3], params.a != 0.0);
    let beta = select(0.0, numerator / previous, previous > 0.0);
    store_y(node, load_x(node) + beta * load_y(node));
}

fn block_at(node: u32) -> mat3x3<f32> {
    let p = 9u * node;
    return mat3x3<f32>(
        projectors[p], projectors[p + 3u], projectors[p + 6u],
        projectors[p + 1u], projectors[p + 4u], projectors[p + 7u],
        projectors[p + 2u], projectors[p + 5u], projectors[p + 8u],
    );
}

/// Coarse block k = the sum of w (P_i P_a) A_ab (P_b P_j) over its fine blocks, plus I - P_i if
/// i = j. The weight is 1/2 for each mid node in a and b. `indices` holds (i, j, first, end) of
/// each of the n coarse blocks, then the fine blocks. `offsets` holds the row of each fine block.
/// The first m nodes are the corners.
@compute @workgroup_size(64)
fn galerkin(@builtin(global_invocation_id) id: vec3<u32>) {
    let k = id.x;
    if k >= params.n {
        return;
    }
    let i = indices[4u * k];
    let j = indices[4u * k + 1u];
    let left = block_at(i);
    let right = block_at(j);
    var sum = mat3x3<f32>();
    for (var c = indices[4u * k + 2u]; c < indices[4u * k + 3u]; c++) {
        let f = indices[4u * params.n + c];
        let a = offsets[f];
        let b = columns[f];
        let v = 9u * f;
        let fine = mat3x3<f32>(
            values[v], values[v + 3u], values[v + 6u],
            values[v + 1u], values[v + 4u], values[v + 7u],
            values[v + 2u], values[v + 5u], values[v + 8u],
        );
        let weight = select(0.5, 1.0, a < params.m) * select(0.5, 1.0, b < params.m);
        sum += weight * ((left * block_at(a)) * fine * (block_at(b) * right));
    }
    if i == j {
        sum += mat3x3<f32>(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0) - left;
    }
    for (var row = 0u; row < 3u; row++) {
        for (var column = 0u; column < 3u; column++) {
            y[9u * k + 3u * row + column] = sum[column][row];
        }
    }
}

/// y = the inverse of P K P + I - P for the Jacobi block of each of the n blocks of the matrix K, in
/// place at the inverse offset of the block. `indices` holds (list start, block size, inverse
/// offset, 0) for each block. The list of a block holds its nodes, then the index of the matrix
/// block of each pair of nodes, row by row, or 0xffffffff. The blocks are symmetric positive
/// definite, so the Gauss-Jordan elimination has no pivoting.
@compute @workgroup_size(64)
fn invert(@builtin(global_invocation_id) id: vec3<u32>) {
    let b = id.x;
    if b >= params.n {
        return;
    }
    let list = indices[4u * b];
    let size = indices[4u * b + 1u];
    let first = indices[4u * b + 2u];
    let width = 3u * size;
    for (var r = 0u; r < size; r++) {
        let left = block_at(indices[list + r]);
        for (var c = 0u; c < size; c++) {
            let f = indices[list + size + size * r + c];
            var sum = mat3x3<f32>();
            if f != 0xffffffffu {
                let v = 9u * f;
                let k = mat3x3<f32>(
                    values[v], values[v + 3u], values[v + 6u],
                    values[v + 1u], values[v + 4u], values[v + 7u],
                    values[v + 2u], values[v + 5u], values[v + 8u],
                );
                sum = left * k * block_at(indices[list + c]);
            }
            if r == c {
                sum += mat3x3<f32>(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0) - left;
            }
            for (var i = 0u; i < 3u; i++) {
                for (var j = 0u; j < 3u; j++) {
                    y[first + width * (3u * r + i) + 3u * c + j] = sum[j][i];
                }
            }
        }
    }
    for (var k = 0u; k < width; k++) {
        let row = first + width * k;
        let scale = 1.0 / y[row + k];
        y[row + k] = 1.0;
        for (var j = 0u; j < width; j++) {
            y[row + j] *= scale;
        }
        for (var i = 0u; i < width; i++) {
            if i == k {
                continue;
            }
            let other = first + width * i;
            let factor = y[other + k];
            y[other + k] = 0.0;
            for (var j = 0u; j < width; j++) {
                y[other + j] -= factor * y[row + j];
            }
        }
    }
}
