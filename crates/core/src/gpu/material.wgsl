// Per element: N node indices, then 1 for the raw material or 0 for the core material.
@group(0) @binding(3) var<storage, read> elements: array<u32>;
@group(0) @binding(4) var<storage, read> displacement: array<f32>;
// Per quadrature point: plastic strain (6), inverse plastic right Cauchy-Green tensor (6) and
// equivalent plastic strain, with the tensors in the order [xx, yy, zz, yz, xz, xy].
@group(0) @binding(5) var<storage, read> history: array<f32>;

var<workgroup> nodal: array<f32, D>;

struct Response {
    c: array<f32, 36>,
    s: array<f32, 9>,
}

struct Return {
    deviatoric: array<f32, 9>,
    direction: array<f32, 9>,
    increment: f32,
    scale: f32,
    beta: f32,
}

fn delta(i: u32, j: u32) -> f32 {
    return select(0.0, 1.0, i == j);
}

fn pair_i(r: u32) -> u32 {
    var values = array<u32, 6>(0u, 1u, 2u, 1u, 0u, 0u);
    return values[r];
}

fn pair_j(r: u32) -> u32 {
    var values = array<u32, 6>(0u, 1u, 2u, 2u, 2u, 1u);
    return values[r];
}

fn det3(m: array<f32, 9>) -> f32 {
    return m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
        + m[2] * (m[3] * m[7] - m[4] * m[6]);
}

fn inv3(m: array<f32, 9>) -> array<f32, 9> {
    let d = det3(m);
    return array<f32, 9>(
        (m[4] * m[8] - m[5] * m[7]) / d, (m[2] * m[7] - m[1] * m[8]) / d, (m[1] * m[5] - m[2] * m[4]) / d,
        (m[5] * m[6] - m[3] * m[8]) / d, (m[0] * m[8] - m[2] * m[6]) / d, (m[2] * m[3] - m[0] * m[5]) / d,
        (m[3] * m[7] - m[4] * m[6]) / d, (m[1] * m[6] - m[0] * m[7]) / d, (m[0] * m[4] - m[1] * m[3]) / d,
    );
}

fn symmetric(v: array<f32, 6>) -> array<f32, 9> {
    return array<f32, 9>(v[0], v[5], v[4], v[5], v[1], v[3], v[4], v[3], v[2]);
}

// Right Cauchy-Green tensor from the displacement gradient H.
fn right_cauchy_green(h: array<f32, 9>) -> array<f32, 9> {
    var c: array<f32, 9>;
    for (var i = 0u; i < 3u; i++) {
        for (var j = 0u; j < 3u; j++) {
            var value = h[3u * i + j] + h[3u * j + i] + delta(i, j);
            for (var k = 0u; k < 3u; k++) {
                value += h[3u * k + i] * h[3u * k + j];
            }
            c[3u * i + j] = value;
        }
    }
    return c;
}

fn strain(h: array<f32, 9>, green: bool) -> array<f32, 9> {
    var e: array<f32, 9>;
    for (var i = 0u; i < 3u; i++) {
        for (var j = 0u; j < 3u; j++) {
            var value = 0.5 * (h[3u * i + j] + h[3u * j + i]);
            if green {
                for (var k = 0u; k < 3u; k++) {
                    value += 0.5 * h[3u * k + i] * h[3u * k + j];
                }
            }
            e[3u * i + j] = value;
        }
    }
    return e;
}

// det(I + H) - 1 without the cancellation of det(F) - 1.
fn volume_change(h: array<f32, 9>) -> f32 {
    return h[0] + h[4] + h[8] + h[0] * h[4] - h[1] * h[3] + h[0] * h[8] - h[2] * h[6]
        + h[4] * h[8] - h[5] * h[7] + det3(h);
}

fn law(m: u32) -> vec4<f32> {
    let o = 73u + 4u * m;
    return vec4<f32>(params[o], params[o + 1u], params[o + 2u], params[o + 3u]);
}

fn elastic(e: array<f32, 9>, m: u32) -> Response {
    var r: Response;
    let voigt = array<f32, 6>(e[0], e[4], e[8], 2.0 * e[5], 2.0 * e[2], 2.0 * e[1]);
    var s: array<f32, 6>;
    for (var i = 0u; i < 6u; i++) {
        for (var j = 0u; j < 6u; j++) {
            let value = params[1u + 36u * m + 6u * i + j];
            r.c[6u * i + j] = value;
            s[i] += value * voigt[j];
        }
    }
    r.s = symmetric(s);
    return r;
}

fn neo_hookean(h: array<f32, 9>, l: vec4<f32>) -> Response {
    var r: Response;
    let jm1 = volume_change(h);
    let j = 1.0 + jm1;
    let c = right_cauchy_green(h);
    let ci = inv3(c);
    let trace_c = c[0] + c[4] + c[8];
    let mu = l.x / (2.0 * (1.0 + l.y));
    let kappa = l.x / (3.0 * (1.0 - 2.0 * l.y));
    let q = mu * pow(j, -2.0 / 3.0);
    let pressure = 0.5 * kappa * jm1 * (2.0 + jm1);
    let a = pressure - q * trace_c / 3.0;
    for (var i = 0u; i < 9u; i++) {
        r.s[i] = a * ci[i] + q * delta(i % 4u, 0u);
    }
    let hydrostatic = kappa * j * j + 2.0 * q * trace_c / 9.0;
    for (var row = 0u; row < 6u; row++) {
        let i = pair_i(row);
        let jj = pair_j(row);
        for (var column = 0u; column < 6u; column++) {
            let k = pair_i(column);
            let ll = pair_j(column);
            r.c[6u * row + column] = hydrostatic * ci[3u * i + jj] * ci[3u * k + ll]
                - 2.0 * q / 3.0 * (ci[3u * i + jj] * delta(k, ll) + delta(i, jj) * ci[3u * k + ll])
                - a * (ci[3u * i + k] * ci[3u * jj + ll] + ci[3u * i + ll] * ci[3u * jj + k]);
        }
    }
    return r;
}

fn radial_return(trial: array<f32, 9>, shear: f32, l: vec4<f32>, committed: f32) -> Return {
    var r: Return;
    var norm = 0.0;
    for (var i = 0u; i < 9u; i++) {
        norm += trial[i] * trial[i];
    }
    let equivalent = sqrt(1.5 * norm);
    let excess = equivalent - (l.z + l.w * committed);
    r.deviatoric = trial;
    r.scale = 1.0;
    if excess <= 0.0 {
        return r;
    }
    r.increment = excess / (3.0 * shear + l.w);
    r.scale = (equivalent - 3.0 * shear * r.increment) / equivalent;
    for (var i = 0u; i < 9u; i++) {
        r.direction[i] = 1.5 * trial[i] / equivalent;
        r.deviatoric[i] = r.scale * trial[i];
    }
    r.beta = l.w / (3.0 * shear + l.w) - r.scale;
    return r;
}

fn additive(total: array<f32, 9>, plastic: array<f32, 9>, committed: f32, m: u32) -> Response {
    let l = law(m);
    var e: array<f32, 9>;
    for (var i = 0u; i < 9u; i++) {
        e[i] = total[i] - plastic[i];
    }
    let trace = e[0] + e[4] + e[8];
    let shear = l.x / (2.0 * (1.0 + l.y));
    let bulk = l.x / (3.0 * (1.0 - 2.0 * l.y));
    var trial: array<f32, 9>;
    for (var i = 0u; i < 9u; i++) {
        trial[i] = 2.0 * shear * (e[i] - trace / 3.0 * delta(i % 4u, 0u));
    }
    let returned = radial_return(trial, shear, l, committed);
    var r: Response;
    if returned.increment == 0.0 {
        let lambda = bulk - 2.0 * shear / 3.0;
        for (var i = 0u; i < 9u; i++) {
            r.s[i] = lambda * trace * delta(i % 4u, 0u) + 2.0 * shear * e[i];
        }
        for (var row = 0u; row < 6u; row++) {
            for (var column = 0u; column < 6u; column++) {
                var value = 0.0;
                if row < 3u && column < 3u {
                    value = lambda + 2.0 * shear * delta(row, column);
                } else if row == column {
                    value = shear;
                }
                r.c[6u * row + column] = value;
            }
        }
        return r;
    }
    for (var i = 0u; i < 9u; i++) {
        r.s[i] = trace * bulk * delta(i % 4u, 0u) + returned.deviatoric[i];
    }
    for (var row = 0u; row < 6u; row++) {
        let i = pair_i(row);
        let j = pair_j(row);
        for (var column = 0u; column < 6u; column++) {
            let k = pair_i(column);
            let ll = pair_j(column);
            r.c[6u * row + column] = bulk * delta(i, j) * delta(k, ll)
                + 2.0 * shear * returned.scale
                    * (0.5 * (delta(i, k) * delta(j, ll) + delta(i, ll) * delta(j, k))
                        - delta(i, j) * delta(k, ll) / 3.0)
                + 4.0 * shear * returned.beta / 3.0 * returned.direction[3u * i + j]
                    * returned.direction[3u * k + ll];
        }
    }
    return r;
}

fn multiplicative(h: array<f32, 9>, a: array<f32, 9>, committed: f32, m: u32) -> Response {
    let l = law(m);
    let jm1 = volume_change(h);
    let jac = 1.0 + jm1;
    let c = right_cauchy_green(h);
    let ci = inv3(c);
    var f = h;
    f[0] += 1.0;
    f[4] += 1.0;
    f[8] += 1.0;
    var b: array<f32, 9>;
    var aca: array<f32, 9>;
    for (var i = 0u; i < 3u; i++) {
        for (var j = 0u; j < 3u; j++) {
            var fa = 0.0;
            var ac = 0.0;
            for (var k = 0u; k < 3u; k++) {
                for (var ll = 0u; ll < 3u; ll++) {
                    fa += f[3u * i + k] * a[3u * k + ll] * f[3u * j + ll];
                    ac += a[3u * i + k] * c[3u * k + ll] * a[3u * ll + j];
                }
            }
            b[3u * i + j] = fa;
            aca[3u * i + j] = ac;
        }
    }
    let trace = b[0] + b[4] + b[8];
    var b_squared = 0.0;
    for (var i = 0u; i < 3u; i++) {
        for (var j = 0u; j < 3u; j++) {
            b_squared += aca[3u * i + j] * c[3u * j + i];
        }
    }
    let hh = 1.5 * (b_squared - trace * trace / 3.0);
    let shear = l.x / (2.0 * (1.0 + l.y));
    let bulk = l.x / (3.0 * (1.0 - 2.0 * l.y));
    let isochoric = pow(jac, -2.0 / 3.0);
    let pressure = 0.5 * bulk * jm1 * (2.0 + jm1);
    var trial: array<f32, 9>;
    var identity = true;
    for (var i = 0u; i < 9u; i++) {
        trial[i] = shear * isochoric * (b[i] - trace / 3.0 * delta(i % 4u, 0u));
        identity = identity && a[i] == delta(i % 4u, 0u);
    }
    let returned = radial_return(trial, shear, l, committed);
    if returned.increment == 0.0 && identity {
        return neo_hookean(h, l);
    }
    let scaled = shear * returned.scale * isochoric;
    let u = pressure - scaled * trace / 3.0;
    var r: Response;
    var scaled_gradient: array<f32, 9>;
    var mean_gradient: array<f32, 9>;
    for (var i = 0u; i < 9u; i++) {
        r.s[i] = u * ci[i] + scaled * a[i];
        var q_gradient = 0.0;
        if returned.increment != 0.0 {
            q_gradient = -ci[i] / 3.0 + 1.5 * aca[i] / hh - 0.5 * trace * a[i] / hh;
        }
        scaled_gradient[i] = shear * isochoric * returned.beta * q_gradient - scaled * ci[i] / 3.0;
        mean_gradient[i] = 0.5 * bulk * jac * jac * ci[i] - (trace * scaled_gradient[i] + scaled * a[i]) / 3.0;
    }
    for (var row = 0u; row < 6u; row++) {
        let i = pair_i(row);
        let k = pair_j(row);
        for (var column = 0u; column < 6u; column++) {
            let ll = pair_i(column);
            let mm = pair_j(column);
            r.c[6u * row + column] = 2.0 * (ci[3u * i + k] * mean_gradient[3u * ll + mm]
                + a[3u * i + k] * scaled_gradient[3u * ll + mm])
                - u * (ci[3u * i + ll] * ci[3u * k + mm] + ci[3u * i + mm] * ci[3u * k + ll]);
        }
    }
    return r;
}

fn material(e: u32, q: u32, m: u32) {
    let base = (e * Q + q) * G;
    var h: array<f32, 9>;
    for (var n = 0u; n < N; n++) {
        for (var i = 0u; i < 3u; i++) {
            let u = nodal[3u * n + i];
            for (var j = 0u; j < 3u; j++) {
                h[3u * i + j] += u * geometry[base + 3u * n + j];
            }
        }
    }
    for (var i = 0u; i < 9u; i++) {
        deformation[q * 9u + i] = h[i] + delta(i % 4u, 0u);
    }
    let kind = u32(params[0]);
    var plastic: array<f32, 6>;
    var inverse: array<f32, 6>;
    var committed = 0.0;
    if kind >= 2u {
        let o = (e * Q + q) * 13u;
        for (var i = 0u; i < 6u; i++) {
            plastic[i] = history[o + i];
            inverse[i] = history[o + 6u + i];
        }
        committed = history[o + 12u];
    }
    var r: Response;
    switch kind {
        case 0u: {
            r = elastic(strain(h, true), m);
        }
        case 1u: {
            r = neo_hookean(h, law(m));
        }
        case 2u: {
            r = additive(strain(h, false), symmetric(plastic), committed, m);
        }
        case 3u: {
            r = additive(strain(h, true), symmetric(plastic), committed, m);
        }
        default: {
            r = multiplicative(h, symmetric(inverse), committed, m);
        }
    }
    for (var i = 0u; i < 36u; i++) {
        material_c[q * 36u + i] = r.c[i];
    }
    stress[q * 6u] = r.s[0];
    stress[q * 6u + 1u] = r.s[4];
    stress[q * 6u + 2u] = r.s[8];
    stress[q * 6u + 3u] = r.s[5];
    stress[q * 6u + 4u] = r.s[2];
    stress[q * 6u + 5u] = r.s[1];
}

@compute @workgroup_size(64)
fn main(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    let e = group.x;
    let cell = e * (N + 1u);
    for (var i = t; i < D; i += THREADS) {
        nodal[i] = displacement[3u * elements[cell + i / 3u] + i % 3u];
    }
    workgroupBarrier();
    if t < Q {
        material(e, t, 1u - elements[cell + N]);
    }
    workgroupBarrier();
    integrate(e, t);
}
