// The host adds N, Q, D, DD, K = ceil(DD / THREADS) and SYMMETRIC before this source.
// One workgroup computes the tangent of one element. A symmetric tangent has DD = D (D + 1) / 2
// entries: the upper triangle, column by column. Else it has DD = D * D entries, row by row.

const THREADS: u32 = 64u;
const G: u32 = 3u * N + 1u;

// [kind, raw D (36), core D (36), raw law (4), core law (4)].
// Kind: 0 elastic, 1 neo-Hookean, 2 small-strain plastic, 3 Green-Lagrange plastic, 4 multiplicative plastic.
// Law: Young's modulus, Poisson's ratio, yield stress, hardening modulus.
@group(0) @binding(0) var<storage, read> params: array<f32>;
// Per quadrature point: 3N shape gradients, then det(J) times the weight.
@group(0) @binding(1) var<storage, read> geometry: array<f32>;
@group(0) @binding(2) var<storage, read_write> tangent: array<f32>;

// Row-major 6 x 6 material tangent, deformation gradient and second Piola-Kirchhoff stress
// [xx, yy, zz, yz, xz, xy] of each quadrature point.
var<workgroup> material_c: array<f32, Q * 36u>;
var<workgroup> deformation: array<f32, Q * 9u>;
var<workgroup> stress: array<f32, Q * 6u>;
var<workgroup> b: array<f32, 6u * D>;
var<workgroup> cb: array<f32, 6u * D>;

fn integrate(e: u32, t: u32) {
    let small = params[0] == 2.0;
    var sum: array<f32, K>;
    for (var q = 0u; q < Q; q++) {
        let base = (e * Q + q) * G;
        for (var c = t; c < D; c += THREADS) {
            let g = base + 3u * (c / 3u);
            let gx = geometry[g];
            let gy = geometry[g + 1u];
            let gz = geometry[g + 2u];
            let component = c % 3u;
            var f0 = select(0.0, 1.0, component == 0u);
            var f1 = select(0.0, 1.0, component == 1u);
            var f2 = select(0.0, 1.0, component == 2u);
            if !small {
                let r = q * 9u + 3u * component;
                f0 = deformation[r];
                f1 = deformation[r + 1u];
                f2 = deformation[r + 2u];
            }
            b[c] = f0 * gx;
            b[D + c] = f1 * gy;
            b[2u * D + c] = f2 * gz;
            b[3u * D + c] = f1 * gz + f2 * gy;
            b[4u * D + c] = f0 * gz + f2 * gx;
            b[5u * D + c] = f0 * gy + f1 * gx;
        }
        workgroupBarrier();
        for (var i = t; i < 6u * D; i += THREADS) {
            let row = i / D;
            let c = i % D;
            var value = 0.0;
            for (var j = 0u; j < 6u; j++) {
                value += material_c[q * 36u + row * 6u + j] * b[j * D + c];
            }
            cb[i] = value;
        }
        workgroupBarrier();
        let factor = geometry[base + 3u * N];
        let s = q * 6u;
        for (var k = 0u; k < K; k++) {
            let i = t + k * THREADS;
            if i < DD {
                var row = i / D;
                var column = i % D;
                if SYMMETRIC {
                    column = u32((sqrt(8.0 * f32(i) + 1.0) - 1.0) * 0.5);
                    if (column + 1u) * (column + 2u) / 2u <= i {
                        column += 1u;
                    }
                    if column * (column + 1u) / 2u > i {
                        column -= 1u;
                    }
                    row = i - column * (column + 1u) / 2u;
                }
                var value = 0.0;
                for (var j = 0u; j < 6u; j++) {
                    value += b[j * D + row] * cb[j * D + column];
                }
                if !small && row % 3u == column % 3u {
                    let ga = base + 3u * (row / 3u);
                    let gb = base + 3u * (column / 3u);
                    let bx = geometry[gb];
                    let by = geometry[gb + 1u];
                    let bz = geometry[gb + 2u];
                    value += geometry[ga] * (stress[s] * bx + stress[s + 5u] * by + stress[s + 4u] * bz)
                        + geometry[ga + 1u] * (stress[s + 5u] * bx + stress[s + 1u] * by + stress[s + 3u] * bz)
                        + geometry[ga + 2u] * (stress[s + 4u] * bx + stress[s + 3u] * by + stress[s + 2u] * bz);
                }
                sum[k] += factor * value;
            }
        }
        workgroupBarrier();
    }
    for (var k = 0u; k < K; k++) {
        let i = t + k * THREADS;
        if i < DD {
            tangent[e * DD + i] = sum[k];
        }
    }
}
