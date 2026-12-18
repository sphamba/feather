use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::Point;
use crate::geometry::bodies;
use crate::geometry::bvh::{Bvh, local_thickness};
use crate::geometry::simplify::{merge, polyline_length, root};
use crate::geometry::{
    FACE_ANGLE_DEG, Geometry, cross, dot, edge_triangles, sub, triangle_normals,
};
use crate::io::stl::Mesh;

/// Uniform background grid of target sizes over one body.
struct Grid {
    lo: Point,
    hi: Point,
    cell: f64,
    n: [usize; 3],
    h: Vec<f64>,
    /// Cells lowered since the last grading.
    lowered: Vec<usize>,
}

/// Target element size on one uniform background grid per body.
pub struct SizeField {
    grids: Vec<Grid>,
    /// STL mesh with its BVH and the body of each triangle, to find the body of a point.
    bodies: Option<(Mesh, Bvh, Vec<u32>)>,
    curvature: Vec<f64>,
    /// Smallest size, the bounding box diagonal / 1000.
    pub h_min: f64,
    /// Narrowest gap to an opposite wall below `h_min`, with its position.
    pub narrow_gap: Option<(f64, Point)>,
    /// Surface samples whose gap g to an opposite wall is below their size, with the size limit
    /// there. Without a wall it is g. With a wall thickness t, the inner wall surface across the
    /// solid of thickness w lies d = max(w - t, w/2) behind the sample. A sphere through a face
    /// and its matched face across the gap then stays out of that surface if the face size is
    /// below sqrt(d (d + g)).
    pub gaps: Vec<(Point, f64)>,
    /// Chord sag limit δ, so that the total volume error Σ area·min(full sag, δ) is ε·V.
    /// Infinite when the size follows the curvature radius.
    pub sag: f64,
}

/// Volume tolerance ε of the chord sag.
pub const SAG_VOLUME: f64 = 0.01;

impl Grid {
    fn new(
        lo: Point,
        hi: Point,
        cell: f64,
        h_global: f64,
        results: Option<&dyn Fn(Point) -> f64>,
    ) -> Self {
        let n = [0, 1, 2].map(|k| (((hi[k] - lo[k]) / cell - 1e-9).ceil().max(1.0)) as usize + 1);
        let mut h = vec![h_global; n[0] * n[1] * n[2]];
        if let Some(r) = results {
            for (i, v) in h.iter_mut().enumerate() {
                let c = [i % n[0], i / n[0] % n[1], i / (n[0] * n[1])];
                *v = v.min(r([0, 1, 2].map(|k| lo[k] + cell * c[k] as f64)));
            }
        }
        let lowered = (0..h.len()).collect();
        Grid {
            lo,
            hi,
            cell,
            n,
            h,
            lowered,
        }
    }

    fn deposit(&mut self, q: Point, s: f64) {
        let c = [0, 1, 2].map(|k| {
            (((q[k] - self.lo[k]) / self.cell).floor().max(0.0) as usize).min(self.n[k] - 2)
        });
        for corner in 0..8 {
            let j = self.index([0, 1, 2].map(|k| c[k] + (corner >> k & 1)));
            if s < self.h[j] {
                self.h[j] = s;
                self.lowered.push(j);
            }
        }
    }

    fn index(&self, i: [usize; 3]) -> usize {
        i[0] + self.n[0] * (i[1] + self.n[1] * i[2])
    }

    /// Gradient-limits the field with ratio g: h(y) <= h(x) + (g-1)|y-x|. The other cells already
    /// hold the limit, so the grading starts from the lowered cells only.
    fn grade(&mut self, g: f64) {
        let n = self.n;
        let mut heap: BinaryHeap<_> = std::mem::take(&mut self.lowered)
            .into_iter()
            .map(|i| Reverse((self.h[i].to_bits(), i)))
            .collect();
        while let Some(Reverse((bits, i))) = heap.pop() {
            if bits != self.h[i].to_bits() {
                continue;
            }
            let c = [i % n[0], i / n[0] % n[1], i / (n[0] * n[1])];
            for d in 0..27 {
                let o = [d % 3, d / 3 % 3, d / 9].map(|x| x as isize - 1);
                let nb = [0, 1, 2].map(|k| c[k] as isize + o[k]);
                if o == [0; 3] || (0..3).any(|k| nb[k] < 0 || nb[k] >= n[k] as isize) {
                    continue;
                }
                let j = self.index(nb.map(|x| x as usize));
                let cand = self.h[i]
                    + (g - 1.0)
                        * self.cell
                        * ((o[0] * o[0] + o[1] * o[1] + o[2] * o[2]) as f64).sqrt();
                if cand < self.h[j] {
                    self.h[j] = cand;
                    heap.push(Reverse((cand.to_bits(), j)));
                }
            }
        }
    }

    /// Trilinear interpolation, clamped to the grid.
    fn at(&self, p: Point) -> f64 {
        let (mut i, mut t) = ([0; 3], [0.0; 3]);
        for k in 0..3 {
            let u = ((p[k] - self.lo[k]) / self.cell).clamp(0.0, (self.n[k] - 1) as f64);
            let f = u.floor().min((self.n[k] - 2) as f64);
            (i[k], t[k]) = (f as usize, u - f);
        }
        let mut sum = 0.0;
        for corner in 0..8 {
            let b = [0, 1, 2].map(|k| corner >> k & 1);
            let w: f64 = (0..3)
                .map(|k| if b[k] == 1 { t[k] } else { 1.0 - t[k] })
                .product();
            if w > 0.0 {
                sum +=
                    w * self.h[i[0] + b[0] + self.n[0] * (i[1] + b[1] + self.n[1] * (i[2] + b[2]))];
            }
        }
        sum
    }
}

impl SizeField {
    /// h(x) = max(h_min, min(h_global, thickness, curvature limit)), min with results(x), gradient-limited with ratio g (h(y) <= h(x) + (g-1)|y-x|).
    /// The curvature limit is the radius R * k_curv. Without `k_curv` it is the chord sag limit
    /// sqrt(8·R·sag), and no limit on a curved region whose full sag R·(1 - cos(φ/2)) over its
    /// turn φ is at most `sag`. Flat faces and free regions use only their full sag of the budget.
    /// Each body has its own grid, so a body does not change the size of another body across a gap.
    /// The gap to an opposite wall does not change the size. It only sets `narrow_gap` and `gaps`.
    /// The first mesh and result-driven meshing both use twice the thickness.
    /// A layered mesh gives its wall thickness t as `wall`. Then the chord sag on curved regions is at
    /// most t/8, so the size there is at most the wall size sqrt(R·t). A round with R < t is never
    /// free. Its size is at most R, or the wall size if its full sag is at most t/8. Else `wall` is
    /// 0.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        geometry: &Geometry,
        bvh: &Bvh,
        h_global: f64,
        k_curv: f64,
        follow_curvature: bool,
        wall: f64,
        g: f64,
        results: Option<&dyn Fn(Point) -> f64>,
    ) -> Self {
        Self::with_free_faces(
            geometry,
            bvh,
            h_global,
            k_curv,
            follow_curvature,
            wall,
            g,
            results,
            &[],
            &[],
        )
    }

    /// Same as `new`, but the local thickness does not limit the size on the faces `free_faces`,
    /// and the curvature does not limit the size on the faces `coarse_faces`.
    #[allow(clippy::too_many_arguments)]
    pub fn with_free_faces(
        geometry: &Geometry,
        bvh: &Bvh,
        h_global: f64,
        k_curv: f64,
        follow_curvature: bool,
        wall: f64,
        g: f64,
        results: Option<&dyn Fn(Point) -> f64>,
        free_faces: &[u32],
        coarse_faces: &[u32],
    ) -> Self {
        let mesh = &geometry.mesh;
        let body = bodies(&mesh.vertices, &mesh.triangles);
        let count = body.iter().max().map_or(1, |&b| b as usize + 1);
        let mut boxes = vec![([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]); count];
        let mut vertex_body = vec![0; mesh.vertices.len()];
        for (tri, &b) in mesh.triangles.iter().zip(&body) {
            for &v in tri {
                vertex_body[v as usize] = b as usize;
                for k in 0..3 {
                    boxes[b as usize].0[k] =
                        boxes[b as usize].0[k].min(mesh.vertices[v as usize][k]);
                    boxes[b as usize].1[k] =
                        boxes[b as usize].1[k].max(mesh.vertices[v as usize][k]);
                }
            }
        }
        if mesh.triangles.is_empty() {
            boxes[0] = ([0.0; 3], [0.0; 3]);
        }
        let (lo, hi) = boxes.iter().fold(
            ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
            |(lo, hi), (a, b)| {
                (
                    [0, 1, 2].map(|k| lo[k].min(a[k])),
                    [0, 1, 2].map(|k| hi[k].max(b[k])),
                )
            },
        );
        let ext = [0, 1, 2].map(|k| hi[k] - lo[k]);
        let (min_ext, max_ext) = (
            ext.iter().copied().fold(f64::INFINITY, f64::min),
            ext.iter().copied().fold(0.0, f64::max),
        );
        // Ceiling: at most 64 cells per axis, so grading finer than bbox/64 is smeared. Upgrade: use an adaptive grid.
        let cell = (min_ext / 32.0).max(max_ext / 64.0);
        let cell = if cell > 0.0 { cell } else { 1.0 };
        let grids = boxes
            .iter()
            .map(|&(lo, hi)| Grid::new(lo, hi, cell, h_global, results))
            .collect();

        let p = |i: u32| mesh.vertices[i as usize];
        let thickness: Vec<f64> = local_thickness(mesh, bvh).iter().map(|t| t * 2.0).collect();
        let mut curvature = vec![f64::INFINITY; mesh.triangles.len()];
        let normals = triangle_normals(&mesh.vertices, &mesh.triangles);
        let area2 = |t: u32| {
            let [a, b, c] = mesh.triangles[t as usize].map(p);
            dot(cross(sub(b, a), sub(c, a)), cross(sub(b, a), sub(c, a))).sqrt()
        };
        let mut links = Vec::new();
        let stl_edges = edge_triangles(&mesh.triangles);
        let cos_face = FACE_ANGLE_DEG.to_radians().cos();
        for (&(a, b), tris) in &stl_edges {
            let &[t0, t1] = &tris[..] else { continue };
            if [t0, t1]
                .iter()
                .any(|&t| coarse_faces.contains(&geometry.triangle_face[t as usize]))
            {
                continue;
            }
            let alignment = dot(normals[t0 as usize], normals[t1 as usize]);
            if alignment < cos_face {
                continue;
            }
            let angle = alignment.clamp(-1.0, 1.0).acos();
            if angle > 0.0 {
                let len = dot(sub(p(b), p(a)), sub(p(b), p(a))).sqrt();
                let radius = (area2(t0) + area2(t1)) / (2.0 * len) / angle;
                for t in [t0, t1] {
                    curvature[t as usize] = curvature[t as usize].min(radius);
                }
            }
            links.push((t0, t1));
        }
        let (limit, sag): (Vec<f64>, f64) = if follow_curvature {
            (
                curvature.iter().map(|radius| radius * k_curv).collect(),
                f64::INFINITY,
            )
        } else {
            // Regions of similar radius, with the turn from the normal farthest from the first one.
            let n = mesh.triangles.len();
            let mut parent: Vec<u32> = (0..n as u32).collect();
            for &(t0, t1) in &links {
                let (r0, r1) = (curvature[t0 as usize], curvature[t1 as usize]);
                if r0.max(r1) <= 2.0 * r0.min(r1) {
                    merge(&mut parent, t0, t1);
                }
            }
            let region: Vec<usize> = (0..n as u32)
                .map(|t| root(&mut parent, t) as usize)
                .collect();
            let (mut first, mut far) = (vec![usize::MAX; n], vec![usize::MAX; n]);
            for (t, &r) in region.iter().enumerate() {
                if first[r] == usize::MAX {
                    (first[r], far[r]) = (t, t);
                } else if dot(normals[t], normals[first[r]])
                    < dot(normals[far[r]], normals[first[r]])
                {
                    far[r] = t;
                }
            }
            let mut turn = vec![0.0_f64; n];
            for (t, &r) in region.iter().enumerate() {
                turn[r] = turn[r].max(dot(normals[t], normals[far[r]]).clamp(-1.0, 1.0).acos());
            }
            let full: Vec<f64> = (0..n)
                .map(|t| {
                    if curvature[t].is_finite() {
                        curvature[t] * (1.0 - (turn[region[t]] / 2.0).cos())
                    } else {
                        0.0
                    }
                })
                .collect();
            // Triangles in increasing full sag stay free while the rest of the budget ε·V,
            // shared over the area that is not free, gives a larger sag.
            let volume: f64 = mesh
                .triangles
                .iter()
                .map(|tri| {
                    let [a, b, c] = tri.map(p);
                    dot(a, cross(b, c)) / 6.0
                })
                .sum();
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by(|&a, &b| full[a].total_cmp(&full[b]));
            let (mut budget, mut rest) = (
                SAG_VOLUME * volume.abs(),
                (0..n as u32).map(area2).sum::<f64>() / 2.0,
            );
            let mut sag = f64::INFINITY;
            for t in order {
                if full[t] * rest > budget {
                    sag = budget / rest;
                    break;
                }
                let area = area2(t as u32) / 2.0;
                (budget, rest) = (budget - area * full[t], rest - area);
            }
            let chord = |t: usize| {
                if wall > 0.0 && 8.0 * full[t] <= wall {
                    wall.min(8.0 * sag)
                } else if wall > 0.0 {
                    wall.min(8.0 * sag).min(curvature[t])
                } else {
                    8.0 * sag
                }
            };
            let free: Vec<bool> = (0..n)
                .map(|t| full[t] <= sag && curvature[t] >= wall)
                .collect();
            let limit = (0..n)
                .map(|t| {
                    if free[t] {
                        f64::INFINITY
                    } else {
                        (curvature[t] * chord(t)).sqrt().max(curvature[t] * k_curv)
                    }
                })
                .collect();
            for t in 0..n {
                if free[t] {
                    curvature[t] = f64::INFINITY;
                }
            }
            (limit, sag)
        };
        let h_min = dot(ext, ext).sqrt() / 1000.0;
        let mut field = SizeField {
            grids,
            bodies: (count > 1).then(|| (mesh.clone(), Bvh::new(mesh), body.clone())),
            curvature,
            h_min,
            narrow_gap: None,
            gaps: Vec::new(),
            sag,
        };
        let mut sharp_ends = vec![(0, 0.0); mesh.vertices.len()];
        for (edge, tangent) in geometry.edges.iter().zip(geometry.tangent_edges()) {
            if tangent || edge.points.is_empty() {
                continue;
            }
            let length = polyline_length(mesh, &edge.points);
            for &point in [
                edge.points.first().expect("an edge has points"),
                edge.points.last().expect("an edge has points"),
            ] {
                sharp_ends[point as usize].0 += 1;
                sharp_ends[point as usize].1 = length;
            }
        }
        for (point, &(ends, length)) in sharp_ends.iter().enumerate() {
            // At the free end of a sharp edge (no other sharp edge, only tangent edges), the faces
            // turn sharply around one point, as at the tip of a cone. 1/18 of the edge length
            // keeps the volume error there small.
            if ends == 1 {
                field.deposit(vertex_body[point], p(point as u32), length / 18.0);
            }
        }
        for (t, &tri) in mesh.triangles.iter().enumerate() {
            let points = tri.map(p);
            let steps = [
                sub(points[1], points[0]),
                sub(points[2], points[1]),
                sub(points[0], points[2]),
            ]
            .into_iter()
            .map(|d| (dot(d, d).sqrt() / cell).ceil() as usize)
            .max()
            .expect("the size list is not empty")
            .max(1);
            for i in 0..=steps {
                for j in 0..=steps - i {
                    let u = i as f64 / steps as f64;
                    let v = j as f64 / steps as f64;
                    let weights = [1.0 - u - v, u, v];
                    let q = [0, 1, 2].map(|k| {
                        weights
                            .iter()
                            .zip(points)
                            .map(|(&w, point)| w * point[k])
                            .sum()
                    });
                    let (sum, weight) = weights
                        .iter()
                        .zip(tri)
                        .filter(|(w, v)| **w > 0.0 && thickness[*v as usize].is_finite())
                        .fold((0.0, 0.0), |(sum, weight), (&w, v)| {
                            (sum + w * thickness[v as usize], weight + w)
                        });
                    let s = if weight > 0.0 && !free_faces.contains(&geometry.triangle_face[t]) {
                        sum / weight
                    } else {
                        f64::INFINITY
                    }
                    .min(limit[t]);
                    let gap = bvh
                        .ray_below(mesh, q, normals[t], s.max(h_min))
                        .filter(|&(_, hit)| {
                            dot(normals[hit as usize], normals[t]) < -0.9
                                && !mesh.triangles[hit as usize].iter().any(|v| tri.contains(v))
                        })
                        .map_or(f64::INFINITY, |(distance, _)| distance);
                    if gap < h_min
                        && field
                            .narrow_gap
                            .is_none_or(|(narrowest, _)| gap < narrowest)
                    {
                        field.narrow_gap = Some((gap, q));
                    }
                    if gap < s {
                        let limit = if wall > 0.0 {
                            let solid = bvh
                                .ray(mesh, q, normals[t].map(|n| -n))
                                .map_or(f64::INFINITY, |(distance, _)| distance);
                            let inner = (solid - wall).max(0.5 * solid);
                            (inner * (inner + gap)).sqrt()
                        } else {
                            gap
                        };
                        field.gaps.push((q, limit));
                    }
                    field.deposit(body[t] as usize, q, s);
                }
            }
        }

        field.grade(g);
        field
    }

    fn deposit(&mut self, body: usize, q: Point, s: f64) {
        if s < f64::INFINITY {
            self.grids[body].deposit(q, s.max(self.h_min));
        }
    }

    fn grade(&mut self, g: f64) {
        for grid in &mut self.grids {
            grid.grade(g);
        }
    }

    /// Body of the point: the only body box that holds it, else the body of the nearest triangle.
    fn body(&self, p: Point) -> usize {
        let Some((mesh, bvh, body)) = &self.bodies else {
            return 0;
        };
        let mut holders = self
            .grids
            .iter()
            .enumerate()
            .filter(|(_, grid)| (0..3).all(|k| grid.lo[k] <= p[k] && p[k] <= grid.hi[k]));
        match (holders.next(), holders.next()) {
            (Some((b, _)), None) => b,
            _ => body[bvh.closest(mesh, p).2 as usize] as usize,
        }
    }

    /// Lowers the size to `s` at each `(point, s)` and grades the field again with ratio g.
    pub fn limit(&mut self, points: &[(Point, f64)], g: f64) {
        if points.is_empty() {
            return;
        }
        for &(q, s) in points {
            self.deposit(self.body(q), q, s);
        }
        self.grade(g);
    }

    /// Infinite on flat triangles and on curved regions that the chord sag rule leaves free.
    pub fn curvature_radius(&self, triangle: u32) -> f64 {
        self.curvature[triangle as usize]
    }

    /// Trilinear interpolation on the grid of the body of `p`, clamped to the grid.
    pub fn at(&self, p: Point) -> f64 {
        self.grids[self.body(p)].at(p)
    }
}
