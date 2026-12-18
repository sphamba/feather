use crate::fem::analysis::elastic::{Layered, part_d};
use crate::fem::analysis::nonlinear::{NonlinearQuadratureState, tensor_voigt};
use crate::fem::element::quadrature::{TET10_POINTS, TET10_WEIGHTS};
use crate::fem::element::shape::tet10_values;
use crate::fem::element::{tet10_det_j, tet10_stresses};
use crate::geometry::Geometry;
use crate::mesh::layer::{LayerMesh, layered_mesh};
use crate::mesh::surface::features::FeatureError;
use crate::mesh::tet10::Tet10Mesh;
use crate::mesh::{Params, Point, TetMesh, mesh};

const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

/// Zienkiewicz-Zhu error estimate of docs/design/0007-refine.md section 1.
pub fn indicator(
    mesh: &Tet10Mesh,
    displacement: &[f64],
    material: [f64; 3],
    layered: Option<Layered>,
    nonlinear: Option<&[[NonlinearQuadratureState; 4]]>,
) -> (Vec<f64>, Vec<f64>) {
    assert_eq!(displacement.len(), 3 * mesh.nodes.len());
    let d = part_d(material[0], material[1], layered);
    let mut sums = vec![[0.0; 6]; mesh.nodes.len()];
    let mut weights = vec![0.0; mesh.nodes.len()];
    let stresses: Vec<_> = mesh
        .tets
        .iter()
        .enumerate()
        .map(|(index, tet)| {
            if let Some(quadrature) = nonlinear {
                quadrature[index].map(|state| tensor_voigt(state.cauchy))
            } else {
                let positions: [Point; 10] = tet.map(|node| mesh.nodes[node as usize]);
                let local: [f64; 30] =
                    std::array::from_fn(|i| displacement[3 * tet[i / 3] as usize + i % 3]);
                tet10_stresses(&positions, &d, &local)
            }
        })
        .collect();

    let mut volumes = Vec::with_capacity(mesh.tets.len());
    for (tet, quadrature) in mesh.tets.iter().zip(&stresses) {
        let positions: [Point; 10] = tet.map(|node| mesh.nodes[node as usize]);
        let volume: f64 = TET10_POINTS
            .iter()
            .zip(TET10_WEIGHTS)
            .map(|(&natural, weight)| tet10_det_j(&positions, natural) * weight)
            .sum();
        volumes.push(volume);
        let mut values = [[0.0; 6]; 10];
        let a = TET10_POINTS[0][0];
        let b = 1.0 - 3.0 * a;
        for component in 0..6 {
            let q = quadrature.map(|stress| stress[component]);
            let sum = q.iter().sum::<f64>();
            for corner in 0..4 {
                values[corner][component] = (q[corner] - a * sum) / (b - a);
            }
            for (local, &[u, v]) in EDGES.iter().enumerate() {
                values[local + 4][component] = 0.5 * (values[u][component] + values[v][component]);
            }
        }
        for local in 0..10 {
            let node = tet[local] as usize;
            for component in 0..6 {
                sums[node][component] += volume * values[local][component];
            }
            weights[node] += volume;
        }
    }
    let recovered: Vec<_> = sums
        .iter()
        .zip(weights)
        .map(|(sum, weight)| {
            if weight > 0.0 {
                sum.map(|value| value / weight)
            } else {
                [0.0; 6]
            }
        })
        .collect();

    let h_e: Vec<_> = mesh
        .tets
        .iter()
        .map(|tet| {
            EDGES
                .iter()
                .map(|&[a, b]| {
                    let pa = mesh.nodes[tet[a] as usize];
                    let pb = mesh.nodes[tet[b] as usize];
                    (0..3).map(|k| (pa[k] - pb[k]).powi(2)).sum::<f64>().sqrt()
                })
                .sum::<f64>()
                / 6.0
        })
        .collect();
    let epsilon_e = mesh
        .tets
        .iter()
        .zip(stresses)
        .zip(volumes)
        .map(|((tet, quadrature), volume)| {
            let positions: [Point; 10] = tet.map(|node| mesh.nodes[node as usize]);
            let mut integral = 0.0;
            for (index, (&natural, weight)) in TET10_POINTS.iter().zip(TET10_WEIGHTS).enumerate() {
                let shape = tet10_values(natural[0], natural[1], natural[2]);
                let squared = (0..6)
                    .map(|component| {
                        let recovered: f64 = tet
                            .iter()
                            .zip(shape)
                            .map(|(&node, value)| value * recovered[node as usize][component])
                            .sum();
                        let difference = recovered - quadrature[index][component];
                        difference * difference
                    })
                    .sum::<f64>();
                integral += tet10_det_j(&positions, natural) * weight * squared;
            }
            integral.sqrt() / volume.sqrt()
        })
        .collect();
    (h_e, epsilon_e)
}

fn sizes_at_reference(h_e: &[f64], epsilon_e: &[f64], epsilon_ref: f64) -> Vec<f64> {
    h_e.iter()
        .zip(epsilon_e)
        .map(|(&h, &epsilon)| {
            h * if epsilon > 0.0 {
                (epsilon_ref / epsilon).sqrt().clamp(0.25, 1.0)
            } else {
                1.0
            }
        })
        .collect()
}

fn predicted_nodes(h_e: &[f64], h_new: &[f64], n_nodes: usize) -> f64 {
    n_nodes as f64 / h_e.len() as f64
        * h_e
            .iter()
            .zip(h_new)
            .map(|(&old, &new)| (old / new).powi(3))
            .sum::<f64>()
}

fn predicted_at_reference(h_e: &[f64], epsilon_e: &[f64], n_nodes: usize, epsilon_ref: f64) -> f64 {
    n_nodes as f64 / h_e.len() as f64
        * epsilon_e
            .iter()
            .map(|&epsilon| {
                if epsilon > epsilon_ref {
                    (epsilon / epsilon_ref).powf(1.5).clamp(1.0, 64.0)
                } else {
                    1.0
                }
            })
            .sum::<f64>()
}

/// Returns the sizes, the reference error, and whether the point limit applied.
pub fn target_size(
    h_e: &[f64],
    epsilon_e: &[f64],
    n_nodes: usize,
    n_target: usize,
    max_refine_points: usize,
) -> (Vec<f64>, f64, bool) {
    assert_eq!(h_e.len(), epsilon_e.len());
    assert!(!h_e.is_empty() && n_nodes > 0 && max_refine_points > 0);
    let limited = n_target > max_refine_points;
    let target = n_target.min(max_refine_points);
    let largest = epsilon_e.iter().copied().fold(0.0_f64, f64::max);
    if largest == 0.0 || epsilon_e.iter().all(|&epsilon| epsilon < 1e-12 * largest) {
        let scale = (n_nodes as f64 / target as f64).cbrt().clamp(0.25, 1.0);
        return (h_e.iter().map(|&h| h * scale).collect(), largest, limited);
    }
    if target <= n_nodes {
        return (h_e.to_vec(), largest, limited);
    }
    let smallest = epsilon_e
        .iter()
        .copied()
        .filter(|&epsilon| epsilon > 0.0)
        .fold(f64::INFINITY, f64::min);
    let mut low = smallest / 16.0;
    let mut high = largest;
    for _ in 0..40 {
        let middle = ((low.ln() + high.ln()) / 2.0).exp();
        if predicted_at_reference(h_e, epsilon_e, n_nodes, middle) > target as f64 {
            low = middle;
        } else {
            high = middle;
        }
    }
    let epsilon_ref = (low.ln() / 2.0 + high.ln() / 2.0).exp();
    (
        sizes_at_reference(h_e, epsilon_e, epsilon_ref),
        epsilon_ref,
        limited,
    )
}

/// Makes the piecewise-constant size function on half the size-field grid.
pub fn size_results(geometry: &Geometry, mesh: &Tet10Mesh, h_new: &[f64]) -> impl Fn(Point) -> f64 {
    assert_eq!(mesh.tets.len(), h_new.len());
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for point in &geometry.mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(point[k]);
            hi[k] = hi[k].max(point[k]);
        }
    }
    if geometry.mesh.vertices.is_empty() {
        (lo, hi) = ([0.0; 3], [0.0; 3]);
    }
    let ext = [0, 1, 2].map(|k| hi[k] - lo[k]);
    let min_ext = ext.iter().copied().fold(f64::INFINITY, f64::min);
    let max_ext = ext.iter().copied().fold(0.0_f64, f64::max);
    let size_cell = (min_ext / 32.0).max(max_ext / 64.0);
    let cell = if size_cell > 0.0 {
        size_cell / 2.0
    } else {
        1.0
    };
    let n = ext.map(|length| ((length / cell).ceil().max(1.0)) as usize);
    let flat = move |i: [usize; 3]| i[0] + n[0] * (i[1] + n[1] * i[2]);
    let coordinate = move |value: f64, low: f64, count: usize| {
        (((value - low) / cell).floor().max(0.0) as usize).min(count - 1)
    };
    let mut grid = vec![f64::INFINITY; n[0] * n[1] * n[2]];
    for (tet, &size) in mesh.tets.iter().zip(h_new) {
        let points = tet.map(|node| mesh.nodes[node as usize]);
        let (mut lower, mut upper) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for point in points {
            for k in 0..3 {
                lower[k] = lower[k].min(point[k]);
                upper[k] = upper[k].max(point[k]);
            }
        }
        let first = [0, 1, 2].map(|k| coordinate(lower[k], lo[k], n[k]));
        let last = [0, 1, 2].map(|k| coordinate(upper[k], lo[k], n[k]));
        for z in first[2]..=last[2] {
            for y in first[1]..=last[1] {
                for x in first[0]..=last[0] {
                    let value = &mut grid[flat([x, y, z])];
                    *value = value.min(size);
                }
            }
        }
    }
    move |point| {
        let i = [0, 1, 2].map(|k| coordinate(point[k], lo[k], n[k]));
        grid[flat(i)]
    }
}

#[allow(clippy::too_many_arguments)]
fn refine_with<T>(
    geometry: &Geometry,
    fe_mesh: &Tet10Mesh,
    h_e: &[f64],
    epsilon_e: &[f64],
    params: &Params,
    mesh: impl Fn(Option<&dyn Fn(Point) -> f64>, &mut dyn FnMut(&str, u32)) -> Result<T, FeatureError>,
    node_count: impl Fn(&T) -> usize,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<(T, bool), FeatureError> {
    let n_nodes = fe_mesh
        .tets
        .iter()
        .flat_map(|tet| tet[..4].iter())
        .copied()
        .max()
        .map_or(0, |node| node as usize + 1);
    let (mut h_new, mut epsilon_ref, limited) = target_size(
        h_e,
        epsilon_e,
        n_nodes,
        n_nodes.saturating_mul(2),
        params.max_refine_points,
    );
    let node_target = predicted_nodes(h_e, &h_new, n_nodes);
    let mut linear = {
        let results = size_results(geometry, fe_mesh, &h_new);
        mesh(Some(&results), progress)?
    };
    let actual = node_count(&linear) as f64;
    if actual < 1.5 * n_nodes as f64 || actual > 2.6 * n_nodes as f64 {
        let uniform = epsilon_ref == 0.0
            || epsilon_e
                .iter()
                .all(|&epsilon| epsilon < 1e-12 * epsilon_e.iter().copied().fold(0.0, f64::max));
        if uniform {
            let scale = (actual / node_target).cbrt();
            for (&old, size) in h_e.iter().zip(&mut h_new) {
                *size = (*size * scale).clamp(old / 4.0, old);
            }
        } else {
            epsilon_ref *= (actual / node_target).powf(2.0 / 3.0);
            h_new = sizes_at_reference(h_e, epsilon_e, epsilon_ref);
        }
        let results = size_results(geometry, fe_mesh, &h_new);
        linear = mesh(Some(&results), progress)?;
    }
    Ok((linear, limited))
}

/// Runs result-driven solid meshing and at most one node-count correction.
pub fn refine_mesh(
    geometry: &Geometry,
    fe_mesh: &Tet10Mesh,
    h_e: &[f64],
    epsilon_e: &[f64],
    params: &Params,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<(TetMesh, bool), FeatureError> {
    refine_with(
        geometry,
        fe_mesh,
        h_e,
        epsilon_e,
        params,
        |results, progress| mesh(geometry, params, results, progress),
        |mesh| mesh.nodes.len(),
        progress,
    )
}

/// Runs result-driven layer-first meshing around `infill` and at most one node-count correction.
#[allow(clippy::too_many_arguments)]
pub fn refine_layer_mesh(
    geometry: &Geometry,
    infill: &Geometry,
    fe_mesh: &Tet10Mesh,
    h_e: &[f64],
    epsilon_e: &[f64],
    thickness: f64,
    params: &Params,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<(LayerMesh, bool), FeatureError> {
    refine_with(
        geometry,
        fe_mesh,
        h_e,
        epsilon_e,
        params,
        |results, progress| layered_mesh(geometry, infill, params, results, thickness, progress),
        |mesh| mesh.nodes.len(),
        progress,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Lock;

    fn one_tet() -> Tet10Mesh {
        Tet10Mesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                [0.5, 0.0, 0.0],
                [0.5, 0.5, 0.0],
                [0.0, 0.5, 0.0],
                [0.0, 0.0, 0.5],
                [0.5, 0.0, 0.5],
                [0.0, 0.5, 0.5],
            ],
            locks: vec![Lock::Free; 10],
            tets: vec![[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]],
            faces: vec![],
            quads: vec![],
            face_ids: vec![],
            warnings: vec![],
        }
    }

    #[test]
    fn uniform_stress_has_zero_error_and_uniform_target_refinement() {
        let mesh = one_tet();
        let displacement = mesh
            .nodes
            .iter()
            .flat_map(|p| {
                [
                    0.002 * p[0] + 0.00125 * p[1] - 0.0006 * p[2],
                    0.00125 * p[0] - 0.001 * p[1] + 0.00105 * p[2],
                    -0.0006 * p[0] + 0.00105 * p[1] + 0.0015 * p[2],
                ]
            })
            .collect::<Vec<_>>();
        let (h, error) = indicator(&mesh, &displacement, [2000.0, 0.3, 0.0], None, None);
        assert!((h[0] - (3.0 + 3.0 * 2.0_f64.sqrt()) / 6.0).abs() < 1e-14);
        assert!(error.iter().all(|error| error.abs() < 1e-10), "{error:?}");

        let (sizes, _, limited) = target_size(&h, &[0.0], 100, 200, 200_000);
        assert!(!limited);
        assert!((sizes[0] - h[0] / 2.0_f64.cbrt()).abs() < 1e-14);
        let (sizes, _, limited) = target_size(&h, &[0.0], 100, 200, 50);
        assert!(limited && sizes[0] == h[0]);
    }

    #[test]
    fn target_size_reaches_the_node_count_and_obeys_clamps_and_limit() {
        let mut state = 17_u64;
        let mut random = move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 11) as f64 / (1_u64 << 53) as f64
        };
        let h: Vec<_> = (0..256).map(|_| 0.5 + random()).collect();
        let error: Vec<_> = (0..256)
            .map(|_| 10.0_f64.powf(-3.0 + 6.0 * random()))
            .collect();
        let (sizes, _, limited) = target_size(&h, &error, 1000, 2000, 200_000);
        assert!(!limited);
        let predicted = predicted_nodes(&h, &sizes, 1000);
        assert!((predicted - 2000.0).abs() <= 20.0, "predicted {predicted}");
        for (&old, &new) in h.iter().zip(&sizes) {
            assert!((old / 4.0..=old).contains(&new), "{old} -> {new}");
        }

        let (_, _, limited) = target_size(&h, &error, 1000, 2000, 1500);
        assert!(limited);
    }
}
