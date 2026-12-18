use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, edge_triangles, sub, triangle_normals, unit};
use crate::mesh::quality::project_face;
use crate::mesh::surface::imprint::{Imprint, PlaneCut, cut_planes};

/// Two geometry faces on the two sides of a thin area of the solid. The inward ray from each
/// triangle center of the source hits the target, against its normal, and the closest point on
/// the target of each vertex of the source is along the normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThinPair {
    /// The face with the larger area, or the only face that the other face covers.
    pub source: u32,
    pub target: u32,
    /// The longest ray between the two faces.
    pub thickness: f64,
    /// The target is larger than the source, so the thin area ends at the cut edges of the source.
    pub partial: bool,
}

/// Cosine of the largest angle between a normal and the reversed normal across a thin area.
const OPPOSITE: f64 = 0.95;

/// Sine of the smallest turn at a convex edge.
const CONVEX: f64 = 0.1;

/// The thin pairs with a thickness less than `h / 2`, where the size limit of twice the local
/// thickness is less than `h`, and less than a quarter of the square root of each face area, so
/// that the two faces are wide and their side faces are narrow. A face can be the target of more
/// than one partial pair.
pub fn thin_pairs(geometry: &Geometry, bvh: &Bvh, h: f64) -> Vec<ThinPair> {
    let mesh = &geometry.mesh;
    let normals = triangle_normals(&mesh.vertices, &mesh.triangles);
    let hit = |t: usize| {
        let corners = mesh.triangles[t].map(|v| mesh.vertices[v as usize]);
        let center = [0, 1, 2].map(|k| corners.iter().map(|p| p[k]).sum::<f64>() / 3.0);
        let (distance, other) = bvh.ray(mesh, center, normals[t].map(|n| -n))?;
        (dot(normals[other as usize], normals[t]) < -OPPOSITE)
            .then(|| (geometry.triangle_face[other as usize], distance))
    };
    let hits: Vec<_> = (0..mesh.triangles.len()).map(hit).collect();
    // The face that all the rays of a face hit, with the longest ray and the face area.
    let partner = |face: u32| {
        let triangles = &geometry.faces[face as usize].triangles;
        let first = hits[*triangles.first()? as usize]?.0;
        let mut thickness: f64 = 0.0;
        let mut area: f64 = 0.0;
        for &t in triangles {
            let (other, distance) = hits[t as usize]?;
            if other != first {
                return None;
            }
            thickness = thickness.max(distance);
            let [a, b, c] = mesh.triangles[t as usize].map(|v| mesh.vertices[v as usize]);
            let normal = cross(sub(b, a), sub(c, a));
            area += 0.5 * dot(normal, normal).sqrt();
        }
        Some((first, thickness, area))
    };
    // The longest offset from a vertex of `face` to its closest point on `other`, if each offset is
    // along the normal of a triangle of `face` at the vertex.
    let covers = |face: u32, other: u32| {
        let mut along = std::collections::HashMap::new();
        for &t in &geometry.faces[face as usize].triangles {
            for v in mesh.triangles[t as usize] {
                let p = mesh.vertices[v as usize];
                let (q, _) = project_face(geometry, bvh, other, p)?;
                let offset = sub(q, p);
                let ok = dot(unit(offset), normals[t as usize]) < -OPPOSITE;
                let length = dot(offset, offset).sqrt();
                let entry = along.entry(v).or_insert((false, length));
                entry.0 |= ok;
            }
        }
        along.values().try_fold(0.0f64, |longest, &(ok, length)| {
            ok.then_some(longest.max(length))
        })
    };
    let partners: Vec<_> = (0..geometry.faces.len() as u32).map(partner).collect();
    let mut pairs = Vec::new();
    for (a, &found) in partners.iter().enumerate() {
        let a = a as u32;
        let Some((b, thickness_a, area_a)) = found else {
            continue;
        };
        let thin = |thickness: f64, area: f64| 2.0 * thickness < h && 4.0 * thickness < area.sqrt();
        if !thin(thickness_a, area_a) {
            continue;
        }
        let Some(offset_a) = covers(a, b) else {
            continue;
        };
        let back = partners[b as usize]
            .filter(|&(back, ..)| back == a)
            .and_then(|found| Some((found, covers(b, a)?)));
        let (thickness, area, partial) = match back {
            Some(((_, thickness_b, area_b), offset_b)) => {
                if b < a {
                    continue;
                }
                let thickness = thickness_a.max(thickness_b).max(offset_a).max(offset_b);
                (thickness, area_a.min(area_b), false)
            }
            None => (thickness_a.max(offset_a), area_a, true),
        };
        if thin(thickness, area) {
            let larger = back.is_some_and(|((_, _, area_b), _)| area_b > area_a);
            let (source, target) = if larger { (b, a) } else { (a, b) };
            let pair = ThinPair {
                source,
                target,
                thickness,
                partial,
            };
            // A target with concave edges has a hole or a notch where the part goes on, which
            // the rays from the source can miss.
            let swapped = ThinPair {
                source: target,
                target: source,
                partial: true,
                ..pair
            };
            let swap = !partial
                && cut_edges(geometry, &pair).is_empty()
                && !cut_edges(geometry, &swapped).is_empty();
            pairs.push(if swap { swapped } else { pair });
        }
    }
    pairs
}

/// The edges of the source where the thin area ends: the concave edges, so that the part goes on
/// past them.
pub fn cut_edges(geometry: &Geometry, pair: &ThinPair) -> Vec<u32> {
    let mesh = &geometry.mesh;
    let around = edge_triangles(&mesh.triangles);
    let normal = |t: u32| {
        let [a, b, c] = mesh.triangles[t as usize].map(|v| mesh.vertices[v as usize]);
        unit(cross(sub(b, a), sub(c, a)))
    };
    let concave = |edge: &crate::geometry::Edge| {
        let [a, b] = [edge.points[0], edge.points[1]];
        let triangles = &around[&(a.min(b), a.max(b))];
        let side = |t: &&u32| geometry.triangle_face[**t as usize] == pair.source;
        let (Some(&inside), Some(&outside)) = (
            triangles.iter().find(side),
            triangles.iter().find(|t| !side(t)),
        ) else {
            return false;
        };
        let tri = mesh.triangles[inside as usize];
        let forward = (0..3).any(|k| tri[k] == a && tri[(k + 1) % 3] == b);
        let along = unit(sub(mesh.vertices[b as usize], mesh.vertices[a as usize]));
        let turn = dot(cross(normal(inside), normal(outside)), along);
        let turn = if forward { turn } else { -turn };
        // At a tangent edge, a round goes in and a fillet goes out.
        let far = mesh.triangles[outside as usize]
            .into_iter()
            .find(|&v| v != a && v != b)
            .expect("a triangle has 3 vertices");
        let rise = dot(
            sub(mesh.vertices[far as usize], mesh.vertices[a as usize]),
            normal(inside),
        );
        turn < -CONVEX || (turn < CONVEX && rise >= 0.0)
    };
    (0..geometry.edges.len() as u32)
        .filter(|&id| {
            let edge = &geometry.edges[id as usize];
            edge.faces.contains(&pair.source) && concave(edge)
        })
        .collect()
}

/// The geometry cut at the planes through the straight cut edges of the thin pairs, along the
/// normal of the source, or `None` if there is no such edge. A pair with a curved cut edge gets
/// no cut. Ceiling: straight cut edges only; cuts along ruled surfaces would also take curved ones.
pub fn cut_thin_areas(geometry: &Geometry, bvh: &Bvh, h: f64) -> Option<Imprint> {
    let mesh = &geometry.mesh;
    let point = |v: u32| mesh.vertices[v as usize];
    let mut planes = Vec::new();
    for pair in thin_pairs(geometry, bvh, h) {
        let mut cuts = Vec::new();
        for edge in cut_edges(geometry, &pair) {
            let points = &geometry.edges[edge as usize].points;
            let [a, b] = [points[0], points[points.len() - 1]].map(point);
            let length = dot(sub(b, a), sub(b, a)).sqrt();
            let along = unit(sub(b, a));
            let straight = points.iter().all(|&v| {
                let offset = sub(point(v), a);
                let off = cross(offset, along);
                dot(off, off).sqrt() <= 1e-6 * length
            });
            if !straight {
                cuts.clear();
                break;
            }
            let (_, t) =
                project_face(geometry, bvh, pair.source, a).expect("the source has facets");
            let [p, q, r] = mesh.triangles[t as usize].map(point);
            let outward = unit(cross(sub(q, p), sub(r, p)));
            cuts.push(PlaneCut {
                origin: a,
                normal: unit(cross(along, outward)),
                along,
                length,
                inward: outward.map(|n| -n),
                depth: 1.01 * pair.thickness,
            });
        }
        planes.extend(cuts);
    }
    (!planes.is_empty()).then(|| cut_planes(geometry, &planes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::stl::Mesh;

    fn block(size: [f64; 3]) -> Geometry {
        let vertices = (0..8)
            .map(|i| [0, 1, 2].map(|k| if i >> k & 1 == 1 { size[k] } else { 0.0 }))
            .collect();
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let triangles = quads
            .iter()
            .flat_map(|&[a, b, c, d]| [[a, b, c], [a, c, d]])
            .collect();
        Geometry::from_mesh(Mesh {
            vertices,
            triangles,
        })
    }

    #[test]
    fn plate_has_one_pair_and_cube_none() {
        let plate = block([20.0, 20.0, 2.0]);
        let pairs = thin_pairs(&plate, &Bvh::new(&plate.mesh), 7.0);
        assert_eq!(pairs.len(), 1);
        assert!((pairs[0].thickness - 2.0).abs() < 1e-9);
        let mut levels = [pairs[0].source, pairs[0].target].map(|face| {
            let t = plate.faces[face as usize].triangles[0];
            plate.mesh.vertices[plate.mesh.triangles[t as usize][0] as usize][2]
        });
        levels.sort_by(f64::total_cmp);
        assert_eq!(levels, [0.0, 2.0]);
        assert!(thin_pairs(&plate, &Bvh::new(&plate.mesh), 4.0).is_empty());
        let cube = block([10.0; 3]);
        assert!(thin_pairs(&cube, &Bvh::new(&cube.mesh), 100.0).is_empty());
    }
}
