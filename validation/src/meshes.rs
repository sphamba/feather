use std::collections::HashMap;

use feather_core::api::mesh::{infill_solid, solid_fraction};
use feather_core::fem::element::prism::{penta15_derivatives, penta15_det_j, penta15_values};
use feather_core::fem::element::pyramid::{pyra13_derivatives, pyra13_det_j, pyra13_values};
use feather_core::fem::element::quadrature::{
    PENTA15_POINTS, PENTA15_WEIGHTS, PYRA13_POINTS, PYRA13_WEIGHTS, TET10_POINTS, TET10_WEIGHTS,
};
use feather_core::fem::element::shape::{
    tet10_derivatives, tet10_values, tri6_derivatives, tri6_values,
};
use feather_core::fem::element::{det3, inv3, tet10_det_j};
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl;
use feather_core::mesh::layer::layered_mesh;
use feather_core::mesh::tet10::tet10;
use feather_core::mesh::{self, Constraints, Lock, Params, Point};

pub fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn unit(a: Point) -> Point {
    let length = dot(a, a).sqrt();
    a.map(|value| value / length)
}

pub const X0: u32 = 1;
pub const X1: u32 = 2;
pub const Y0: u32 = 3;
pub const Z0: u32 = 5;
pub const INNER: u32 = 7;
pub const OUTER: u32 = 8;
/// The end faces of the second bar of `bar_pair`: the contact face, then the far end.
pub const X2: u32 = 9;
pub const X3: u32 = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    Tet10,
    Penta15,
    Pyra13,
    Mix,
    /// The app path: an STL, the app mesher and the app solve.
    Production,
}

impl Family {
    pub const ALL: [Family; 5] = [
        Family::Tet10,
        Family::Penta15,
        Family::Pyra13,
        Family::Mix,
        Family::Production,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Family::Tet10 => "tet10",
            Family::Penta15 => "penta15",
            Family::Pyra13 => "pyra13",
            Family::Mix => "mix",
            Family::Production => "production",
        }
    }

    /// The Mix pattern repeats on 2 x 2 hex cells across the columns. It is symmetric in `i` and
    /// `j`, so the 3 blocks of the sphere shell meet with conforming faces.
    fn split(self, i: usize, j: usize) -> Split {
        match self {
            Family::Tet10 => Split::Tet,
            Family::Penta15 => Split::Prism(2),
            Family::Pyra13 => Split::Pyramid,
            Family::Mix => match (i % 2, j % 2) {
                (0, 0) => Split::Tet,
                (0, 1) => Split::Prism(1),
                (1, 0) => Split::Prism(0),
                _ => Split::Pyramid,
            },
            Family::Production => unreachable!("The app mesher meshes this family."),
        }
    }
}

#[derive(Clone, Copy)]
enum Split {
    Tet,
    Prism(usize),
    Pyramid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Tet,
    Prism,
    Pyramid,
}

type Key = [i64; 4];

/// A structured block of hex cells. `key` maps a local lattice point, 4 steps for each cell,
/// to a global key. It must be affine, so that the middle of 2 keys is the key of the middle.
struct Block<'a> {
    cells: [usize; 3],
    key: &'a dyn Fn([i64; 3]) -> Key,
}

const PERMUTATIONS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];
const SQUARE: [[i64; 2]; 4] = [[0, 0], [1, 0], [1, 1], [0, 1]];
const TET_EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
const PRISM_EDGES: [[usize; 2]; 9] = [
    [0, 1],
    [1, 2],
    [2, 0],
    [3, 4],
    [4, 5],
    [5, 3],
    [0, 3],
    [1, 4],
    [2, 5],
];
const PYRAMID_EDGES: [[usize; 2]; 8] = [
    [0, 1],
    [1, 2],
    [2, 3],
    [3, 0],
    [0, 4],
    [1, 4],
    [2, 4],
    [3, 4],
];
const TET_FACES: [&[usize]; 4] = [
    &[0, 2, 1, 6, 5, 4],
    &[0, 1, 3, 4, 8, 7],
    &[1, 2, 3, 5, 9, 8],
    &[0, 3, 2, 7, 9, 6],
];
const PRISM_FACES: [&[usize]; 5] = [
    &[0, 1, 2, 6, 7, 8],
    &[3, 4, 5, 9, 10, 11],
    &[0, 1, 4, 3, 6, 13, 9, 12],
    &[1, 2, 5, 4, 7, 14, 10, 13],
    &[2, 0, 3, 5, 8, 12, 11, 14],
];
const PYRAMID_FACES: [&[usize]; 5] = [
    &[0, 1, 2, 3, 5, 6, 7, 8],
    &[0, 1, 4, 5, 10, 9],
    &[1, 2, 4, 6, 11, 10],
    &[2, 3, 4, 7, 12, 11],
    &[3, 0, 4, 8, 9, 12],
];

impl Kind {
    fn corners(self) -> usize {
        match self {
            Kind::Tet => 4,
            Kind::Prism => 6,
            Kind::Pyramid => 5,
        }
    }

    fn faces(self) -> &'static [&'static [usize]] {
        match self {
            Kind::Tet => &TET_FACES,
            Kind::Prism => &PRISM_FACES,
            Kind::Pyramid => &PYRAMID_FACES,
        }
    }

    fn shape(self, natural: Point) -> (Vec<f64>, Vec<Point>) {
        let [a, b, c] = natural;
        match self {
            Kind::Tet => (
                tet10_values(a, b, c).into(),
                tet10_derivatives(a, b, c).into(),
            ),
            Kind::Prism => (
                penta15_values(a, b, c).into(),
                penta15_derivatives(a, b, c).into(),
            ),
            Kind::Pyramid => (
                pyra13_values(a, b, c).into(),
                pyra13_derivatives(a, b, c).into(),
            ),
        }
    }

    fn center(self) -> Point {
        match self {
            Kind::Tet => [0.25; 3],
            Kind::Prism => [1.0 / 3.0, 1.0 / 3.0, 0.0],
            Kind::Pyramid => [0.0, 0.0, 0.25],
        }
    }

    fn inside(self, [a, b, c]: Point, tolerance: f64) -> bool {
        match self {
            Kind::Tet => a.min(b).min(c) >= -tolerance && a + b + c <= 1.0 + tolerance,
            Kind::Prism => {
                a.min(b) >= -tolerance && a + b <= 1.0 + tolerance && c.abs() <= 1.0 + tolerance
            }
            Kind::Pyramid => {
                c >= -tolerance
                    && c <= 1.0 + tolerance
                    && a.abs().max(b.abs()) <= 1.0 - c + tolerance
            }
        }
    }
}

pub struct Mesh {
    pub nodes: Vec<Point>,
    pub tets: Vec<[u32; 10]>,
    pub prisms: Vec<[u32; 15]>,
    pub pyramids: Vec<[u32; 13]>,
    /// Boundary faces, TRI6 or QUAD8, with the outward normal.
    pub faces: Vec<Vec<u32>>,
    pub face_ids: Vec<u32>,
    pub volume: f64,
    pub app: Option<App>,
}

/// The app data of a Production mesh.
pub struct App {
    pub geometry: Geometry,
    pub locks: Vec<Lock>,
    pub faces: Vec<[u32; 6]>,
    pub quads: Vec<[u32; 8]>,
    /// STL face id of each face, then of each quad.
    pub face_ids: Vec<u32>,
    /// The validation id of each STL face id.
    pub ids: HashMap<u32, u32>,
    /// The cells with the filament material, in the order tets, prisms, pyramids. The other cells
    /// have the infill material.
    pub raw_cells: Vec<bool>,
    pub infill: f64,
}

/// The bytes of an ASCII STL with these triangles.
fn ascii_stl(triangles: &[[Point; 3]]) -> Vec<u8> {
    let mut text = String::from("solid part\n");
    for triangle in triangles {
        text += "facet normal 0 0 0\nouter loop\n";
        for [x, y, z] in triangle {
            text += &format!("vertex {x} {y} {z}\n");
        }
        text += "endloop\nendfacet\n";
    }
    text += "endsolid part\n";
    text.into_bytes()
}

/// The app default line width.
pub const LINE_WIDTH: f64 = 0.4;
/// The app default walls: 3 walls of the line width.
pub const WALL: f64 = 3.0 * LINE_WIDTH;
/// The app default infill fraction.
pub const INFILL: f64 = 0.2;

/// The app mesh path of `Part::mesh` with the default walls: the mesher with the default settings
/// at the size `diag/(4n)`. `n = 1` is the default size. Below 100 % infill, the layer mesh of the
/// walls and the core, else the curved TET10 mesh. `None` is the mesh of the default infill with
/// the filament material in the core, so the part has one material. `Some(infill)` is the mesh and
/// the material of this infill fraction. Each STL face must get 1 validation id from `classify`.
fn production(
    triangles: &[[Point; 3]],
    n: usize,
    points: Vec<Point>,
    infill: Option<f64>,
    classify: &dyn Fn(Point, Point) -> u32,
) -> Result<Mesh, String> {
    let mut surface = stl::parse(&ascii_stl(triangles)).map_err(|error| error.to_string())?;
    stl::fuse_gaps(&mut surface);
    let geometry = Geometry::from_mesh(surface);
    let vertices = &geometry.mesh.vertices;
    let diagonal = (0..3)
        .map(|k| {
            let low = vertices.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
            let high = vertices
                .iter()
                .map(|p| p[k])
                .fold(f64::NEG_INFINITY, f64::max);
            (high - low).powi(2)
        })
        .sum::<f64>()
        .sqrt();
    let params = Params {
        h_global: diagonal / (4 * n) as f64,
        constraints: Constraints {
            points,
            zones: Vec::new(),
            // Each face can take a support or a load, so its tangent edges stay mesh edges.
            edges: (0..geometry.edges.len() as u32).collect(),
        },
        ..Params::default()
    };
    let mesh_infill = infill.unwrap_or(INFILL);
    let mut cache = None;
    let solid = infill_solid(&mut cache, &geometry, WALL, mesh_infill, Some(LINE_WIDTH))?;
    let (mut mesh, locks, faces, quads, face_ids, raw_cells) = match solid {
        Some(solid) => {
            let layer = layered_mesh(&geometry, solid, &params, None, WALL, &mut |_, _| {})
                .map_err(|error| error.to_string())?;
            let mesh = Mesh {
                nodes: layer.nodes,
                tets: layer.tets,
                prisms: layer.prisms,
                pyramids: layer.pyramids,
                faces: layer
                    .faces
                    .iter()
                    .map(|face| face.to_vec())
                    .chain(layer.quads.iter().map(|face| face.to_vec()))
                    .collect(),
                face_ids: Vec::new(),
                volume: 0.0,
                app: None,
            };
            (
                mesh,
                layer.locks,
                layer.faces,
                layer.quads,
                layer.face_ids,
                layer
                    .raw_tets
                    .into_iter()
                    .chain(layer.raw_prisms)
                    .chain(layer.raw_pyramids)
                    .collect(),
            )
        }
        None => {
            let linear = mesh::mesh(&geometry, &params, None, &mut |_, _| {})
                .map_err(|error| error.to_string())?;
            let solid = tet10(&linear, &geometry, &Bvh::new(&geometry.mesh));
            let mesh = Mesh {
                nodes: solid.nodes,
                tets: solid.tets,
                prisms: Vec::new(),
                pyramids: Vec::new(),
                faces: solid
                    .faces
                    .iter()
                    .map(|face| face.to_vec())
                    .chain(solid.quads.iter().map(|face| face.to_vec()))
                    .collect(),
                face_ids: Vec::new(),
                volume: 0.0,
                app: None,
            };
            let raw_cells = vec![solid_fraction(WALL, mesh_infill) >= 1.0; mesh.tets.len()];
            let (faces, quads) = (solid.faces, solid.quads);
            (mesh, solid.locks, faces, quads, solid.face_ids, raw_cells)
        }
    };
    mesh.volume = mesh.check_jacobians()?;
    mesh.face_ids = mesh
        .faces
        .iter()
        .map(|face| {
            let (center, normal) = mesh.face_center(face);
            classify(center, unit(normal))
        })
        .collect();
    let mut ids = HashMap::new();
    for (&stl_id, &id) in face_ids.iter().zip(&mesh.face_ids) {
        if *ids.entry(stl_id).or_insert(id) != id {
            return Err(format!("The STL face {stl_id} has 2 validation ids."));
        }
    }
    mesh.app = Some(App {
        geometry,
        locks,
        faces,
        quads,
        face_ids,
        ids,
        raw_cells,
        infill: infill.unwrap_or(1.0),
    });
    Ok(mesh)
}

fn bar_id(normal: Point) -> u32 {
    let axis = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    [X0, Y0, Z0][axis] + u32::from(normal[axis] > 0.0)
}

/// A hex grid of `cells` on the box `[0, size]`. The prism axis and the columns of the Mix
/// pattern are along x. The Production family meshes the box with `n = cells[1]`, and the 2
/// root points of `sliding_root` are nodes.
pub fn bar(family: Family, size: Point, cells: [usize; 3]) -> Result<Mesh, String> {
    if family == Family::Production {
        return production_bar(size, cells[1], None);
    }
    let key = |[p, q, r]: [i64; 3]| [r, p, q, 0];
    let quarters = [cells[0], cells[1], cells[2]].map(|count| 4.0 * count as f64);
    build(
        &|i, j| family.split(i, j),
        &[Block {
            cells: [cells[1], cells[2], cells[0]],
            key: &key,
        }],
        &|key| std::array::from_fn(|axis| key[axis] as f64 / quarters[axis] * size[axis]),
        &|_, normal| bar_id(normal),
    )
}

/// The 12 triangles of the box `[low, high]`.
fn box_triangles(low: Point, high: Point) -> Vec<[Point; 3]> {
    let corner = |bits: usize| std::array::from_fn(|k| [low, high][bits >> k & 1][k]);
    let mut triangles = Vec::new();
    for axis in 0..3 {
        let (u, v) = (1 << ((axis + 1) % 3), 1 << ((axis + 2) % 3));
        for base in [0, 1 << axis] {
            let quad = [base, base | u, base | u | v, base | v].map(corner);
            triangles.extend([[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]]);
        }
    }
    triangles
}

/// The Production mesh of the box `[0, size]` with `n` and the `infill` of `production`. The 2
/// root points of `sliding_root` are nodes.
pub fn production_bar(size: Point, n: usize, infill: Option<f64>) -> Result<Mesh, String> {
    let points = vec![[0.0, 0.5 * size[1], 0.0], [0.0, 0.5 * size[1], size[2]]];
    let triangles = box_triangles([0.0; 3], size);
    production(&triangles, n, points, infill, &|_, normal| bar_id(normal))
}

/// 2 bars `[0, size]` of `cells` on the x axis with the gap `gap` between them. The end faces are
/// `X0`, `X1` (the first bar), `X2` and `X3` (the second bar). The Production family meshes the 2
/// bars as one STL with `n = cells[1]`.
pub fn bar_pair(family: Family, size: Point, gap: f64, cells: [usize; 3]) -> Result<Mesh, String> {
    let shift = size[0] + gap;
    let ends = [0.0, size[0], shift, shift + size[0]];
    let classify = |center: Point, normal: Point| match ends
        .iter()
        .position(|end| (center[0] - end).abs() < 1e-9 * ends[3])
    {
        Some(index) if normal[0].abs() > 0.5 => [X0, X1, X2, X3][index],
        _ => bar_id(normal),
    };
    if family == Family::Production {
        let triangles = [
            box_triangles([0.0; 3], size),
            box_triangles([shift, 0.0, 0.0], [ends[3], size[1], size[2]]),
        ]
        .concat();
        return production(&triangles, cells[1], Vec::new(), None, &classify);
    }
    let keys = [0, 1].map(|bar| move |[p, q, r]: [i64; 3]| [r, p, q, bar]);
    let quarters = cells.map(|count| 4.0 * count as f64);
    build(
        &|i, j| family.split(i, j),
        &keys.each_ref().map(|key| Block {
            cells: [cells[1], cells[2], cells[0]],
            key,
        }),
        &|key| {
            let x = key[0] as f64 / quarters[0] * size[0] + key[3] as f64 * shift;
            std::array::from_fn(|axis| match axis {
                0 => x,
                _ => key[axis] as f64 / quarters[axis] * size[axis],
            })
        },
        &classify,
    )
}

/// Divisions of a quarter circle of the Production STL. A multiple of 3, so that the point
/// `r (1, 1, 1)/√3` is an STL vertex.
const ARC: usize = 120;

/// The 1/8 thick sphere shell in the positive octant, as 3 blocks of a cubed sphere with `n` by
/// `n` cells on the surface and `m` cells through the thickness. The Production family meshes the
/// shell with `n`, and the inner point on `(1, 1, 1)` is a node.
pub fn sphere(family: Family, radii: [f64; 2], n: usize, m: usize) -> Result<Mesh, String> {
    let [inner, outer] = radii;
    let classify =
        |center: Point, _: Point| match center.iter().position(|&value| value.abs() < 1e-9 * outer)
        {
            Some(axis) => [X0, Y0, Z0][axis],
            None if dot(center, center).sqrt() < 0.5 * (inner + outer) => INNER,
            None => OUTER,
        };
    if family == Family::Production {
        let point = |radius: f64, [i, j]: [usize; 2]| {
            unit([i, j, ARC - i - j].map(|value| value as f64)).map(|value| radius * value)
        };
        let mut triangles = Vec::new();
        for radius in radii {
            for i in 0..ARC {
                for j in 0..ARC - i {
                    triangles.push([[i, j], [i + 1, j], [i, j + 1]].map(|key| point(radius, key)));
                    if i + j + 1 < ARC {
                        triangles.push(
                            [[i + 1, j], [i + 1, j + 1], [i, j + 1]].map(|key| point(radius, key)),
                        );
                    }
                }
            }
        }
        let layers = ARC / 3;
        let radius = |k: usize| inner + (outer - inner) * k as f64 / layers as f64;
        let arcs: [&dyn Fn(usize) -> [usize; 2]; 3] = [&|i| [i, ARC - i], &|i| [0, i], &|i| [i, 0]];
        for arc in arcs {
            for i in 0..ARC {
                for k in 0..layers {
                    let quad = [(i, k), (i + 1, k), (i + 1, k + 1), (i, k + 1)]
                        .map(|(i, k)| point(radius(k), arc(i)));
                    triangles.extend([[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]]);
                }
            }
        }
        let corner = unit([1.0; 3]).map(|value| inner * value);
        return production(&triangles, n, vec![corner], None, &classify);
    }
    let side = 4 * n as i64;
    let x = |[p, q, r]: [i64; 3]| [side, p, q, r];
    let y = |[p, q, r]: [i64; 3]| [p, side, q, r];
    let z = |[p, q, r]: [i64; 3]| [p, q, side, r];
    let blocks = [&x as &dyn Fn([i64; 3]) -> Key, &y, &z].map(|key| Block {
        cells: [n, n, m],
        key,
    });
    build(
        &|i, j| family.split(i, j),
        &blocks,
        &|key| {
            let radius = inner + (outer - inner) * key[3] as f64 / (4 * m) as f64;
            unit([key[0] as f64, key[1] as f64, key[2] as f64]).map(|value| radius * value)
        },
        &classify,
    )
}

fn cell(kind: Kind, mut corners: Vec<Key>, position: &dyn Fn(Key) -> Point) -> (Kind, Vec<Key>) {
    let x: Vec<Point> = corners.iter().map(|&key| position(key)).collect();
    let axes = match kind {
        Kind::Pyramid => [1, 3, 4],
        _ => [1, 2, 3],
    };
    let volume = det3(axes.map(|corner| sub(x[corner], x[0])));
    // PENTA15 has the reference axis from the outer to the inner triangle opposite to the normal.
    if (kind == Kind::Prism) == (volume > 0.0) {
        match kind {
            Kind::Tet => corners.swap(1, 2),
            Kind::Prism => {
                corners.swap(1, 2);
                corners.swap(4, 5);
            }
            Kind::Pyramid => corners.swap(1, 3),
        }
    }
    let edges: &[[usize; 2]] = match kind {
        Kind::Tet => &TET_EDGES,
        Kind::Prism => &PRISM_EDGES,
        Kind::Pyramid => &PYRAMID_EDGES,
    };
    for &[a, b] in edges {
        corners.push(std::array::from_fn(|i| (corners[a][i] + corners[b][i]) / 2));
    }
    (kind, corners)
}

fn build(
    split: &dyn Fn(usize, usize) -> Split,
    blocks: &[Block],
    position: &dyn Fn(Key) -> Point,
    classify: &dyn Fn(Point, Point) -> u32,
) -> Result<Mesh, String> {
    let mut cells = Vec::new();
    for block in blocks {
        let [ni, nj, nk] = block.cells;
        for k in 0..nk {
            for j in 0..nj {
                for i in 0..ni {
                    let at = |offset: [i64; 3]| {
                        (block.key)([
                            4 * i as i64 + offset[0],
                            4 * j as i64 + offset[1],
                            4 * k as i64 + offset[2],
                        ])
                    };
                    let corner = |c: [i64; 3]| at(c.map(|value| 4 * value));
                    match split(i, j) {
                        Split::Tet => {
                            for permutation in PERMUTATIONS {
                                let mut c = [0; 3];
                                let mut corners = vec![corner(c)];
                                for axis in permutation {
                                    c[axis] = 1;
                                    corners.push(corner(c));
                                }
                                cells.push(cell(Kind::Tet, corners, position));
                            }
                        }
                        Split::Prism(axis) => {
                            let (p, q) = match axis {
                                0 => (1, 2),
                                1 => (0, 2),
                                _ => (0, 1),
                            };
                            for triangle in [[0, 1, 2], [0, 2, 3]] {
                                let mut corners = Vec::new();
                                for side in 0..2 {
                                    for vertex in triangle {
                                        let mut c = [0; 3];
                                        c[axis] = side;
                                        [c[p], c[q]] = SQUARE[vertex];
                                        corners.push(corner(c));
                                    }
                                }
                                cells.push(cell(Kind::Prism, corners, position));
                            }
                        }
                        Split::Pyramid => {
                            for axis in 0..3 {
                                let (p, q) = ((axis + 1) % 3, (axis + 2) % 3);
                                for side in 0..2 {
                                    let mut corners: Vec<Key> = SQUARE
                                        .iter()
                                        .map(|&[a, b]| {
                                            let mut c = [0; 3];
                                            c[axis] = side;
                                            c[p] = a;
                                            c[q] = b;
                                            corner(c)
                                        })
                                        .collect();
                                    corners.push(at([2; 3]));
                                    cells.push(cell(Kind::Pyramid, corners, position));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Corner nodes come first: the multigrid takes them as the linear level.
    let mut index = HashMap::new();
    let mut keys = Vec::new();
    for corners in [true, false] {
        for (kind, cell) in &cells {
            let range = if corners {
                0..kind.corners()
            } else {
                kind.corners()..cell.len()
            };
            for &key in &cell[range] {
                index.entry(key).or_insert_with(|| {
                    keys.push(key);
                    keys.len() as u32 - 1
                });
            }
        }
    }
    let mut mesh = Mesh {
        nodes: keys.iter().map(|&key| position(key)).collect(),
        tets: Vec::new(),
        prisms: Vec::new(),
        pyramids: Vec::new(),
        faces: Vec::new(),
        face_ids: Vec::new(),
        volume: 0.0,
        app: None,
    };
    for (kind, cell) in cells {
        let ids: Vec<u32> = cell.iter().map(|key| index[key]).collect();
        match kind {
            Kind::Tet => mesh.tets.push(ids.try_into().unwrap()),
            Kind::Prism => mesh.prisms.push(ids.try_into().unwrap()),
            Kind::Pyramid => mesh.pyramids.push(ids.try_into().unwrap()),
        }
    }
    mesh.volume = mesh.check_jacobians()?;
    mesh.faces = mesh.boundary_faces()?;
    mesh.face_ids = mesh
        .faces
        .iter()
        .map(|face| {
            let (center, normal) = mesh.face_center(face);
            classify(center, unit(normal))
        })
        .collect();
    Ok(mesh)
}

impl Mesh {
    pub fn cells(&self) -> impl Iterator<Item = (Kind, &[u32])> {
        let tets = self.tets.iter().map(|cell| (Kind::Tet, &cell[..]));
        let prisms = self.prisms.iter().map(|cell| (Kind::Prism, &cell[..]));
        let pyramids = self.pyramids.iter().map(|cell| (Kind::Pyramid, &cell[..]));
        tets.chain(prisms).chain(pyramids)
    }

    pub fn cell_count(&self) -> usize {
        self.tets.len() + self.prisms.len() + self.pyramids.len()
    }

    fn positions<const N: usize>(&self, cell: &[u32; N]) -> [Point; N] {
        cell.map(|node| self.nodes[node as usize])
    }

    /// The volume. The Jacobian determinant must be positive at each quadrature point.
    fn check_jacobians(&self) -> Result<f64, String> {
        let mut determinants = Vec::new();
        for tet in &self.tets {
            let positions = self.positions(tet);
            determinants.extend(
                TET10_POINTS
                    .iter()
                    .zip(TET10_WEIGHTS)
                    .map(|(&point, weight)| (tet10_det_j(&positions, point), weight)),
            );
        }
        for prism in &self.prisms {
            let positions = self.positions(prism);
            determinants.extend(
                PENTA15_POINTS
                    .iter()
                    .zip(PENTA15_WEIGHTS)
                    .map(|(&point, weight)| (penta15_det_j(&positions, point), weight)),
            );
        }
        for pyramid in &self.pyramids {
            let positions = self.positions(pyramid);
            determinants.extend(
                PYRA13_POINTS
                    .iter()
                    .zip(PYRA13_WEIGHTS)
                    .map(|(&point, weight)| (pyra13_det_j(&positions, point), weight)),
            );
        }
        if let Some((determinant, _)) = determinants
            .iter()
            .find(|(value, _)| value.is_nan() || *value <= 0.0)
        {
            return Err(format!(
                "Jacobian determinant {determinant} is not positive."
            ));
        }
        Ok(determinants
            .iter()
            .map(|(determinant, weight)| determinant * weight)
            .sum())
    }

    /// Each interior face has 2 cells with the same nodes. Returns the faces with 1 cell, with
    /// the outward normal.
    fn boundary_faces(&self) -> Result<Vec<Vec<u32>>, String> {
        let mut faces = Vec::new();
        for (kind, cell) in self.cells() {
            let center = self.mean(&cell[..kind.corners()]);
            for local in kind.faces() {
                let face: Vec<u32> = local.iter().map(|&i| cell[i]).collect();
                let mut corners = [u32::MAX; 4];
                let count = face.len() / 2;
                corners[..count].copy_from_slice(&face[..count]);
                corners.sort_unstable();
                faces.push((corners, face, center));
            }
        }
        faces.sort_by_key(|face| face.0);
        let mut boundary = Vec::new();
        for group in faces.chunk_by(|a, b| a.0 == b.0) {
            match group {
                [(_, face, center)] => {
                    let (middle, normal) = self.face_center(face);
                    let mut face = face.clone();
                    if dot(normal, sub(middle, *center)) < 0.0 {
                        let count = face.len() / 2;
                        face[1..count].reverse();
                        face[count..].reverse();
                    }
                    boundary.push(face);
                }
                [(_, a, _), (_, b, _)] => {
                    let mut a = a.clone();
                    let mut b = b.clone();
                    a.sort_unstable();
                    b.sort_unstable();
                    if a != b {
                        return Err(format!("Face {a:?} and face {b:?} do not agree."));
                    }
                }
                _ => {
                    return Err(format!("Face {:?} has {} cells.", group[0].0, group.len()));
                }
            }
        }
        // A quadrilateral face against 2 triangles leaves 3 shared corners on 2 boundary faces.
        let mut triples = Vec::new();
        for (index, face) in boundary.iter().enumerate() {
            let corners = &face[..face.len() / 2];
            let skips = if corners.len() == 3 { 3..4 } else { 0..4 };
            for skip in skips {
                let mut triple: Vec<u32> = (0..corners.len())
                    .filter(|&i| i != skip)
                    .map(|i| corners[i])
                    .collect();
                triple.sort_unstable();
                triples.push((triple, index));
            }
        }
        triples.sort();
        if let Some(pair) = triples.windows(2).find(|pair| pair[0].0 == pair[1].0) {
            return Err(format!(
                "Face {:?} and face {:?} do not agree.",
                boundary[pair[0].1], boundary[pair[1].1]
            ));
        }
        Ok(boundary)
    }

    fn mean(&self, nodes: &[u32]) -> Point {
        let mut sum = [0.0; 3];
        for &node in nodes {
            for (total, value) in sum.iter_mut().zip(self.nodes[node as usize]) {
                *total += value / nodes.len() as f64;
            }
        }
        sum
    }

    fn face_center(&self, face: &[u32]) -> (Point, Point) {
        let corners: Vec<Point> = face[..face.len() / 2]
            .iter()
            .map(|&node| self.nodes[node as usize])
            .collect();
        let normal = if corners.len() == 3 {
            cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]))
        } else {
            cross(sub(corners[2], corners[0]), sub(corners[3], corners[1]))
        };
        (self.mean(&face[..face.len() / 2]), normal)
    }

    /// The STL face ids of the validation id `id`. A hand-built mesh gives the faces to the app
    /// solve with the validation ids.
    pub fn app_ids(&self, id: u32) -> Vec<u32> {
        let Some(app) = &self.app else {
            return vec![id];
        };
        let ids = app.ids.iter();
        ids.filter(|&(_, &value)| value == id)
            .map(|(&stl_id, _)| stl_id)
            .collect()
    }

    pub fn nodes_on(&self, id: u32) -> Vec<u32> {
        let mut nodes: Vec<u32> = self
            .faces
            .iter()
            .zip(&self.face_ids)
            .filter(|(_, face_id)| **face_id == id)
            .flat_map(|(face, _)| face.iter().copied())
            .collect();
        nodes.sort_unstable();
        nodes.dedup();
        nodes
    }

    /// Quadrature points of the boundary faces with this id: 3 x 3 Gauss points, collapsed on
    /// the triangles.
    pub fn face_points(&self, id: u32) -> Vec<FacePoint> {
        let root = 0.5 * 0.6f64.sqrt();
        let gauss = [
            (0.5 - root, 5.0 / 18.0),
            (0.5, 8.0 / 18.0),
            (0.5 + root, 5.0 / 18.0),
        ];
        let mut points = Vec::new();
        for (face, _) in self
            .faces
            .iter()
            .zip(&self.face_ids)
            .filter(|(_, face_id)| **face_id == id)
        {
            for &(u, wu) in &gauss {
                for &(v, wv) in &gauss {
                    let (values, derivatives, weight) = if face.len() == 6 {
                        let (a, b) = (u, v * (1.0 - u));
                        (
                            tri6_values(a, b).to_vec(),
                            tri6_derivatives(a, b).to_vec(),
                            wu * wv * (1.0 - u),
                        )
                    } else {
                        let (values, derivatives) = quad8(2.0 * u - 1.0, 2.0 * v - 1.0);
                        (values.to_vec(), derivatives.to_vec(), 4.0 * wu * wv)
                    };
                    let mut point = [0.0; 3];
                    let mut tangents = [[0.0; 3]; 2];
                    for (local, &node) in face.iter().enumerate() {
                        let x = self.nodes[node as usize];
                        for i in 0..3 {
                            point[i] += values[local] * x[i];
                            tangents[0][i] += derivatives[local][0] * x[i];
                            tangents[1][i] += derivatives[local][1] * x[i];
                        }
                    }
                    let normal = cross(tangents[0], tangents[1]);
                    points.push(FacePoint {
                        point,
                        normal: unit(normal),
                        area: dot(normal, normal).sqrt() * weight,
                        nodes: face.clone(),
                        values,
                    });
                }
            }
        }
        points
    }

    /// The displacement and its gradient at a point, the mean over the cells that contain it.
    pub fn sample(&self, displacement: &[f64], point: Point) -> Option<Sample> {
        let mut found = Vec::new();
        for (kind, cell) in self.cells() {
            let x: Vec<Point> = cell.iter().map(|&node| self.nodes[node as usize]).collect();
            let outside = (0..3).any(|i| {
                let low = x.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min);
                let high = x.iter().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max);
                point[i] < low - 1e-9 || point[i] > high + 1e-9
            });
            if outside {
                continue;
            }
            let mut natural = kind.center();
            let mut result = None;
            for _ in 0..50 {
                let (values, derivatives) = kind.shape(natural);
                let mut position = [0.0; 3];
                let mut jacobian = [[0.0; 3]; 3];
                for (local, p) in x.iter().enumerate() {
                    for i in 0..3 {
                        position[i] += values[local] * p[i];
                        for j in 0..3 {
                            jacobian[i][j] += p[i] * derivatives[local][j];
                        }
                    }
                }
                let inverse = inv3(jacobian);
                let residual = sub(point, position);
                let step: Point = std::array::from_fn(|i| dot(inverse[i], residual));
                if dot(residual, residual).sqrt() < 1e-11 {
                    result = Some((values, derivatives, inverse));
                    break;
                }
                for i in 0..3 {
                    natural[i] += step[i];
                }
                if kind == Kind::Pyramid {
                    natural[2] = natural[2].min(1.0 - 1e-6);
                }
                if !natural.iter().all(|value| value.is_finite()) {
                    break;
                }
            }
            let Some((values, derivatives, inverse)) = result else {
                continue;
            };
            if !kind.inside(natural, 1e-9) {
                continue;
            }
            let mut sample = Sample::default();
            for (local, &node) in cell.iter().enumerate() {
                let u: Point = std::array::from_fn(|i| displacement[3 * node as usize + i]);
                let gradient: Point = std::array::from_fn(|j| {
                    (0..3).map(|k| inverse[k][j] * derivatives[local][k]).sum()
                });
                for i in 0..3 {
                    sample.displacement[i] += values[local] * u[i];
                    for j in 0..3 {
                        sample.gradient[i][j] += u[i] * gradient[j];
                    }
                }
            }
            found.push(sample);
        }
        if found.is_empty() {
            return None;
        }
        let count = found.len() as f64;
        let mut mean = Sample::default();
        for sample in &found {
            for i in 0..3 {
                mean.displacement[i] += sample.displacement[i] / count;
                for j in 0..3 {
                    mean.gradient[i][j] += sample.gradient[i][j] / count;
                }
            }
        }
        Some(mean)
    }
}

pub struct FacePoint {
    pub point: Point,
    pub normal: Point,
    pub area: f64,
    pub nodes: Vec<u32>,
    pub values: Vec<f64>,
}

#[derive(Default)]
pub struct Sample {
    pub displacement: Point,
    /// `gradient[i][j]` is the derivative of displacement `i` along `j`.
    pub gradient: [[f64; 3]; 3],
}

fn quad8(s: f64, t: f64) -> ([f64; 8], [[f64; 2]; 8]) {
    let mut values = [0.0; 8];
    let mut derivatives = [[0.0; 2]; 8];
    for (corner, [a, b]) in SQUARE.iter().enumerate() {
        let (a, b) = (2.0 * *a as f64 - 1.0, 2.0 * *b as f64 - 1.0);
        values[corner] = (1.0 + a * s) * (1.0 + b * t) * (a * s + b * t - 1.0) / 4.0;
        derivatives[corner] = [
            a * (1.0 + b * t) * (2.0 * a * s + b * t) / 4.0,
            b * (1.0 + a * s) * (a * s + 2.0 * b * t) / 4.0,
        ];
    }
    values[4] = (1.0 - s * s) * (1.0 - t) / 2.0;
    values[5] = (1.0 + s) * (1.0 - t * t) / 2.0;
    values[6] = (1.0 - s * s) * (1.0 + t) / 2.0;
    values[7] = (1.0 - s) * (1.0 - t * t) / 2.0;
    derivatives[4] = [-s * (1.0 - t), -(1.0 - s * s) / 2.0];
    derivatives[5] = [(1.0 - t * t) / 2.0, -(1.0 + s) * t];
    derivatives[6] = [-s * (1.0 + t), (1.0 - s * s) / 2.0];
    derivatives[7] = [-(1.0 - t * t) / 2.0, -(1.0 - s) * t];
    (values, derivatives)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_key([p, q, r]: [i64; 3]) -> Key {
        [p, q, r, 0]
    }

    fn area(mesh: &Mesh, id: u32) -> f64 {
        mesh.face_points(id).iter().map(|point| point.area).sum()
    }

    #[test]
    fn one_hex_of_each_pattern_fills_the_hex() {
        for (family, faces) in Family::ALL.into_iter().zip([12, 8, 6, 12]) {
            let mesh = bar(family, [2.0, 3.0, 4.0], [1, 1, 1]).unwrap();
            assert!((mesh.volume - 24.0).abs() < 1e-12, "{family:?}");
            assert_eq!(mesh.faces.len(), faces, "{family:?}");
            for (id, expected) in (X0..=Z0 + 1).zip([12.0, 12.0, 8.0, 8.0, 6.0, 6.0]) {
                assert!(
                    (area(&mesh, id) - expected).abs() < 1e-12,
                    "{family:?} {id}"
                );
                for point in mesh.face_points(id) {
                    assert!(dot(point.normal, sub(point.point, [1.0, 1.5, 2.0])) > 0.0);
                }
            }
        }
    }

    #[test]
    fn the_mix_pattern_has_each_family() {
        let mesh = bar(Family::Mix, [4.0, 4.0, 4.0], [2, 4, 4]).unwrap();
        assert!((mesh.volume - 64.0).abs() < 1e-12);
        let cells = mesh.cell_count() as f64;
        for count in [mesh.tets.len(), mesh.prisms.len(), mesh.pyramids.len()] {
            assert!(count as f64 >= 0.2 * cells);
        }
    }

    #[test]
    fn the_sphere_blocks_conform_for_each_family() {
        let volume = std::f64::consts::PI / 6.0 * 7.0;
        for family in Family::ALL {
            let mesh = sphere(family, [1.0, 2.0], 2, 1).unwrap();
            assert!((mesh.volume / volume - 1.0).abs() < 2e-3, "{family:?}");
            let inner = area(&mesh, INNER) / (std::f64::consts::PI / 2.0);
            assert!((inner - 1.0).abs() < 2e-3, "{family:?}");
            for id in [X0, Y0, Z0] {
                let plane = area(&mesh, id) / (3.0 * std::f64::consts::PI / 4.0);
                assert!((plane - 1.0).abs() < 2e-3, "{family:?} {id}");
            }
        }
    }

    #[test]
    fn a_pyramid_hex_beside_a_tet_hex_fails_the_face_check() {
        let result = build(
            &|i, _| if i == 0 { Split::Pyramid } else { Split::Tet },
            &[Block {
                cells: [2, 1, 1],
                key: &box_key,
            }],
            &|key| [key[0] as f64, key[1] as f64, key[2] as f64],
            &|_, _| 0,
        );
        assert!(result.is_err_and(|error| error.contains("do not agree")));
    }

    #[test]
    fn a_flat_cell_fails_the_jacobian_check() {
        let result = build(
            &|_, _| Split::Tet,
            &[Block {
                cells: [1, 1, 1],
                key: &box_key,
            }],
            &|key| [key[0] as f64, key[1] as f64, 0.0],
            &|_, _| 0,
        );
        assert!(result.is_err_and(|error| error.contains("Jacobian")));
    }

    #[test]
    fn a_sample_gives_a_linear_field_exactly() {
        let mesh = bar(Family::Mix, [2.0, 2.0, 2.0], [2, 2, 2]).unwrap();
        let gradient = [[0.1, 0.2, -0.3], [0.4, -0.5, 0.6], [0.7, 0.8, 0.9]];
        let u: Vec<f64> = mesh
            .nodes
            .iter()
            .flat_map(|&x| gradient.map(|row| dot(row, x)))
            .collect();
        for point in [[0.3, 1.0, 1.7], [1.0, 1.0, 1.0], [2.0, 0.5, 0.0]] {
            let sample = mesh.sample(&u, point).unwrap();
            for i in 0..3 {
                assert!((sample.displacement[i] - dot(gradient[i], point)).abs() < 1e-12);
                for j in 0..3 {
                    assert!((sample.gradient[i][j] - gradient[i][j]).abs() < 1e-12);
                }
            }
        }
    }
}
