use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, sub, triangle_normals};

/// Two geometry faces on the two sides of a thin area of the solid. The inward ray from each
/// triangle center of one face hits the other face, against its normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThinPair {
    /// The face with the larger area.
    pub source: u32,
    pub target: u32,
    /// The longest ray between the two faces.
    pub thickness: f64,
}

/// Cosine of the largest angle between a normal and the reversed normal across a thin area.
const OPPOSITE: f64 = 0.95;

/// The thin pairs with a thickness less than `h / 2`, where the size limit of twice the local
/// thickness is less than `h`, and less than a quarter of the square root of each face area, so
/// that the two faces are wide and their side faces are narrow.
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
    let partners: Vec<_> = (0..geometry.faces.len() as u32).map(partner).collect();
    let mut pairs = Vec::new();
    for (a, &found) in partners.iter().enumerate() {
        let a = a as u32;
        let Some((b, thickness_a, area_a)) = found else {
            continue;
        };
        let Some((back, thickness_b, area_b)) = partners[b as usize] else {
            continue;
        };
        let thickness = thickness_a.max(thickness_b);
        if a < b && back == a && 2.0 * thickness < h && 4.0 * thickness < area_a.min(area_b).sqrt()
        {
            let (source, target) = if area_b > area_a { (b, a) } else { (a, b) };
            pairs.push(ThinPair {
                source,
                target,
                thickness,
            });
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stl::Mesh;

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
