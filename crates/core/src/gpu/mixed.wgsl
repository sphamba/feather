// Per quadrature point: material tangent (36), deformation gradient (9) and stress (6) from the CPU.
@group(0) @binding(3) var<storage, read> points: array<f32>;

@compute @workgroup_size(64)
fn main(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    let e = group.x;
    for (var i = t; i < Q * 51u; i += THREADS) {
        let q = i / 51u;
        let k = i % 51u;
        let value = points[e * Q * 51u + i];
        if k < 36u {
            material_c[q * 36u + k] = value;
        } else if k < 45u {
            deformation[q * 9u + k - 36u] = value;
        } else {
            stress[q * 6u + k - 45u] = value;
        }
    }
    workgroupBarrier();
    integrate(e, t);
}
