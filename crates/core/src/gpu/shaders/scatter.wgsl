
// Adds the element tangents of one color of the batch to the f32 BSR matrix. The elements of a
// color have no shared nodes, so no two threads add to the same block. One thread adds one 3x3
// block. `scatter` holds the first entry in `order` and the element count of the color.
@group(0) @binding(6) var<storage, read> order: array<u32>;
// The matrix block of each node pair of each element.
@group(0) @binding(7) var<storage, read> targets: array<u32>;
@group(0) @binding(8) var<storage, read_write> matrix: array<f32>;
@group(0) @binding(9) var<uniform> scatter_range: vec4<u32>;

@compute @workgroup_size(64)
fn scatter(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(num_workgroups) groups: vec3<u32>,
) {
    let index = id.x + 64u * groups.x * id.y;
    if index >= scatter_range.y * N * N {
        return;
    }
    let e = order[scatter_range.x + index / (N * N)];
    let pair = index % (N * N);
    let first_row = 3u * (pair / N);
    let first_column = 3u * (pair % N);
    let block = 9u * targets[e * N * N + pair];
    for (var i = 0u; i < 3u; i++) {
        for (var j = 0u; j < 3u; j++) {
            let row = first_row + i;
            let column = first_column + j;
            var k = D * row + column;
            if SYMMETRIC {
                let high = max(row, column);
                k = high * (high + 1u) / 2u + min(row, column);
            }
            matrix[block + 3u * i + j] += tangent[e * DD + k];
        }
    }
}
