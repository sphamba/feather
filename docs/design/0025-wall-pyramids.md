# Exact wall thickness with pyramid transitions

Status: Done

This plan replaces the height reduction, the component tet fallback and the retry loops of `docs/design/0024-wall-prisms.md` section 3. The element and solve rules of that document stay, except where this plan adds the pyramid.

## 1. Goal

1. The surface mesh is made one time.
2. The prism layer is exactly `t` thick at each surface vertex, except at a collapsed vertex.
3. A vertex collapses (height 0) only where the part is thin or where a prism at full height is not valid.
4. A prism with one collapsed vertex becomes a PYRA13. A prism with two collapsed vertices becomes a TET10. A prism with three collapsed vertices has no cell, and its outer face is on the core boundary.
5. The core is made from the resulting boundary. No core step moves, splits or removes a boundary node, edge or face.
6. Only the layer rebuild of section 5 can change the layer after the core starts. It never changes the wall thickness. If the core cannot be made after the rebuild, the mesher stops with a clear error.

## 2. Mesh steps

1. **Bypass.** At `r = 1` or `t = 0`, use the Delaunay mesher with no layer, as now.
2. **Surface.** One remesh with the size `min(size(p), size(p - t n))`, as now.
3. **Directions.** As now: the miter vector `d` with `|d| <= 2`. If the limit applies, or if `n_i . d <= 0` for an incident face, the vertex collapses.
4. **Thin rule.** `c_i` is the inward ray clearance of vertex `i`. The vertex collapses if `c_i < 2t + a size(p_i)`, with `a = 0.5`. The core gap between two walls is then at least half an element. A collapsed area becomes tets, and the material rule of `docs/design/0024-wall-prisms.md` section 2.2 makes these tets raw.
5. **Heights.** `h_i = t` at each vertex that does not collapse. There is no smoothing and no 0.9 reduction.
6. **Envelope check.** Make the cells of rule 1.4. Check each PENTA6, PYRA5 and TET4 for a positive volume and a positive `det J` at the sample points. Check that no two inner faces that do not share a vertex intersect, and that no extrusion segment crosses a face. Check that no two inner faces that do not share a vertex are nearer than `0.25 size(p)`. Each check that fails collapses its vertices. Repeat until no check fails. A vertex never returns to full height, so the loop stops after at most one pass for each vertex.
7. **Core boundary.** The exposed faces of the layer cells and the outer faces of the fully collapsed prisms. Each node of this boundary is frozen: the inner nodes have `Inner`, and the outer nodes keep their STL lock and become frozen too. An outer face on the core boundary keeps its STL face id.
8. **Core.** Delaunay insertion, boundary recovery, refinement, quality and feature separation on each connected component. All new nodes are `Free` interior nodes. Section 4 lists the quality methods.
9. **Materials.** Prisms, pyramids and layer tets are raw. Core tets use the rule of `docs/design/0024-wall-prisms.md` section 2.2.
10. **Quadratic conversion.** As now, with the PYRA13 mid-edge nodes in the same global mid-edge map. The quad base of a pyramid shares its 4 corner and 4 mid-edge nodes with the side face of the next prism, so the mesh is conforming.
11. **Output.** As now, plus `pyramids: Vec<[u32; 13]>`.

## 3. PYRA13 element

| Item              | Decision                                                                                                                                                                     |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Nodes             | 0 to 3 quad base, 4 apex, 5 to 8 base mid-edges, 9 to 12 lateral mid-edges. Wave S2 confirms the order.                                                                      |
| Shapes            | The 13-node serendipity pyramid with rational shape functions. Wave S2 gives the formulas and the source.                                                                    |
| Integration       | A collapsed-hexahedron rule, or the pyramid rule that S2 recommends. Use the same rule for stiffness, mass, geometric stiffness, the nonlinear laws and the stress recovery. |
| Coarse level      | PYRA5 in the mixed multigrid.                                                                                                                                                |
| Preconditioner    | Each full vertical edge of the pyramid is a column block, as for prisms.                                                                                                     |
| Display and slice | The pyramid splits into sub-tets for the slice, through its quadratic nodes, as the TET10 and PENTA15 do.                                                                    |
| Surface           | The outer triangle of a pyramid is a TRI6 outer face.                                                                                                                        |

## 4. Core quality with a frozen boundary

| Method              | Changes                                                                                                                         |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Edge and face flips | Interior faces and edges only                                                                                                   |
| Smoothing           | Free interior nodes only                                                                                                        |
| Refinement          | Free interior points. A point that would be on or too near the boundary moves to the interior or is not used.                   |
| Sliver repair       | Perturb or exude the free nodes of a sliver. If all four nodes of a sliver are on the boundary, insert one free interior point. |
| Feature separation  | Only free interior points                                                                                                       |

The quality of a tet at the boundary is limited by its boundary triangle. The quality report gives the worst tets at the boundary and in the interior separately.

## 5. Retries

| Retry                                                                                                                                                                             | Status  | Reason                                                                                                                                                                    |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Envelope collapse (step 6)                                                                                                                                                        | Stays   | It runs before the core and only collapses vertices.                                                                                                                      |
| Recovery with a larger enclosure                                                                                                                                                  | Stays   | It changes only the auxiliary points outside the part.                                                                                                                    |
| Recovery with free interior seed points                                                                                                                                           | Stays   | It adds only free interior points.                                                                                                                                        |
| A larger Steiner budget                                                                                                                                                           | Stays   | It adds only free interior points.                                                                                                                                        |
| Quality retry with more rounds                                                                                                                                                    | Stays   | It changes only the interior.                                                                                                                                             |
| Layer rebuild at the failure position: first flip the outer diagonals, then split the outer surface locally (at most 2 times at one position), then collapse the failing vertices | Stays   | Each action keeps the wall thickness. A flip never repeats a triangle set, a split has a limit at each position, and a vertex collapses only one time, so the loop stops. |
| Height reduction (`0.9 h`)                                                                                                                                                        | Removed | It makes the wall thinner than `t`.                                                                                                                                       |
| Remesh of the full part with a smaller size                                                                                                                                       | Removed | The local split does the same work only where it is necessary.                                                                                                            |
| Component tet fallback (`docs/design/0024-wall-prisms.md` section 3.3)                                                                                                            | Removed | Pyramids replace it.                                                                                                                                                      |

The error names the cause and the position: for example "The core boundary near (x, y, z) cannot be recovered". The user can then change the mesh size, the wall count or the simplification. A collapsed vertex keeps the wall thickness through the material rule of `docs/design/0024-wall-prisms.md` section 2.2: the tets there are raw if their centroid is nearer than `t` to the surface.

## 6. Waves

| Wave | Content                                                                                                                                                                                                                                                                                                                     | Acceptance                                                                                                                                                                                                                                                                                                                                                                                                                | Needs                              |
| ---- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| S2   | Search, with no repository code. (1) PYRA13 shape functions, node order, conformity with PENTA15 and TET10 faces, and the apex singularity. (2) Integration rules for PYRA13 and PYRA5. (3) Boundary recovery with only interior Steiner points: when it can fail, and the known methods. Write the results into section 7. | Each question has an answer with a source, or a scratch calculation.                                                                                                                                                                                                                                                                                                                                                      | none                               |
| Y1   | PYRA13 kernel in `fem/pyramid.rs`: shapes, integration, `B`, stiffness, self-weight, recovery, geometric stiffness, nonlinear laws.                                                                                                                                                                                         | Partition of unity, finite-difference derivatives, exact integration of the S2 monomials, symmetry, rank 33, constant-strain patch, a face trace equal to the PENTA15 quad face and the TET10 triangle face.                                                                                                                                                                                                              | S2                                 |
| Y2   | Solve and display: assembly, mixed multigrid with PYRA5, column blocks, contact, buckling, post-processing, API, TypeScript transfer, slice and element labels.                                                                                                                                                             | Mixed patch test with prisms, pyramids and tets. Thread-count identity. `r = 1` bit for bit. Slice tests on pyramids.                                                                                                                                                                                                                                                                                                     | Y1                                 |
| Y3   | Mesher of section 2 and section 5 in `mesh/layer.rs` and `mesh/delaunay_mesher.rs`. Replace the layer rebuild with the flip, local split and collapse order of section 5. Delete the height smoothing, the 0.45 and 0.9 rules, the height reduction, the remesh retry and the component tet fallback.                       | Each vertex that does not collapse has `h = t` exactly. A cube has no pyramid. A rib thinner than `2t` is fully raw. A slot and a sharp concave corner give pyramids with positive `det J`. The core boundary is the same before and after the core steps. The rebuild never changes `h` of a vertex that does not collapse. The bracket meshes in less time than now. Bracket wall iterations at most 3 times the solid. | none (mesh only), Y2 (solve tests) |
| Y4   | Validation and docs: thin-plate bending, cylinder stress ratio, bracket, and the update of `docs/design/0024-wall-prisms.md` sections 2.2, 3 and 7.                                                                                                                                                                         | Tip displacement within 5 % of the TET10 reference. All app assets mesh with no error at the default settings.                                                                                                                                                                                                                                                                                                            | Y2, Y3                             |

Order: S2, then Y1 and the mesh part of Y3 at the same time, then Y2, then the rest of Y3, then Y4.

## 7. Results

### 7.1 PYRA13 definition

Use the Bedrosian serendipity element below. It is the rational form used by GetFEM. Its node order agrees with VTK. Code_Aster gives the same element on a rotated square base. Sources: [Bedrosian 1992](https://doi.org/10.1002/nme.1620350106), [GetFEM implementation](https://github.com/getfem/getfem/blob/master/src/getfem_fem.cc#L1449-L1514), [VTK node order](https://vtk.org/doc/nightly/html/classvtkQuadraticPyramid.html), [Code_Aster R3.01.01](https://code-aster.org/doc/v16/man_r/r3/r3.01.01.pdf), pages 24 to 26.

The reference domain is

```text
q = 1 - z,  0 <= z < 1,  -q <= x <= q,  -q <= y <= q.
```

| Node | Reference coordinates `(x, y, z)` | Edge        |
| ---- | --------------------------------- | ----------- |
| 0    | `(-1, -1, 0)`                     | Base corner |
| 1    | `(1, -1, 0)`                      | Base corner |
| 2    | `(1, 1, 0)`                       | Base corner |
| 3    | `(-1, 1, 0)`                      | Base corner |
| 4    | `(0, 0, 1)`                       | Apex        |
| 5    | `(0, -1, 0)`                      | `0-1`       |
| 6    | `(1, 0, 0)`                       | `1-2`       |
| 7    | `(0, 1, 0)`                       | `2-3`       |
| 8    | `(-1, 0, 0)`                      | `3-0`       |
| 9    | `(-1/2, -1/2, 1/2)`               | `0-4`       |
| 10   | `(1/2, -1/2, 1/2)`                | `1-4`       |
| 11   | `(1/2, 1/2, 1/2)`                 | `2-4`       |
| 12   | `(-1/2, 1/2, 1/2)`                | `3-4`       |

For base corner `i = 0, 1, 2, 3`, define

```text
s = (-1, 1, 1, -1),  t = (-1, -1, 1, 1)
c_i = (s_i x + t_i y - 1) / 4
p_i = 1 + s_i x + t_i y - z.
```

The shape functions are

```text
N_i   = c_i (p_i + s_i t_i x y / q),       i = 0, 1, 2, 3
N_4   = z (2 z - 1)
N_5   = (1 - x - z) (1 - y - z) (1 + x - z) / (2 q)
N_6   = (1 + x - z) (1 - y - z) (1 + y - z) / (2 q)
N_7   = (1 - x - z) (1 + x - z) (1 + y - z) / (2 q)
N_8   = (1 - x - z) (1 - y - z) (1 + y - z) / (2 q)
N_9+i = z (1 + s_i x - z) (1 + t_i y - z) / q,  i = 0, 1, 2, 3.
```

At the apex, use the nodal limit `N_4 = 1` and `N_i = 0` for `i != 4`. Do not evaluate the rational expressions or their derivatives at `z = 1`.

| Face               | Nonzero shape functions in Q8 or TRI6 order |
| ------------------ | ------------------------------------------- |
| Base `(0,1,2,3)`   | `Q8(0,1,2,3,5,6,7,8)`                       |
| Triangle `(0,1,4)` | `TRI6(0,1,4,5,10,9)`                        |
| Triangle `(1,2,4)` | `TRI6(1,2,4,6,11,10)`                       |
| Triangle `(2,3,4)` | `TRI6(2,3,4,7,12,11)`                       |
| Triangle `(3,0,4)` | `TRI6(3,0,4,8,9,12)`                        |

The Q8 order is four corners, then edges `0-1`, `1-2`, `2-3`, `3-0`. The TRI6 order is three corners, then edges `0-1`, `1-2`, `2-0`. Thus the base is the PENTA15 quad face. Each side is a TET10 triangle face.

The scratch calculation `/tmp/pyramid_s2.py` evaluated the formulas at all nodes and at 1 000 deterministic random interior points. It gave these maximum absolute errors.

| Check                                                | Maximum error |
| ---------------------------------------------------- | ------------- |
| Kronecker delta `N_i(node_j) = delta_ij`             | `0`           |
| Partition of unity                                   | `6.66e-16`    |
| Every monomial in `P2 = {1,x,y,z,x2,y2,z2,xy,xz,yz}` | `6.66e-16`    |
| Base trace against Q8                                | `2.22e-16`    |
| Four side traces against TRI6                        | `4.44e-16`    |

The denominator `q` makes the gradient singular at the apex. Its limit depends on the approach direction. For example, put `x = u q`, `y = v q`, `z = 1 - q`. Then `dN_0/dx -> (1-v)/4` as `q -> 0`. The Duffy map also has a zero Jacobian at the apex. Use only integration points with `z < 1`. Obtain an apex stress by extrapolation from interior points. Do not divide by `q` at the apex. The completeness of `P1` still gives a constant physical gradient for an affine displacement on an affine pyramid.

### 7.2 Integration

Use a collapsed-hexahedron Gauss rule. Let `(g_a^(n), w_a^(n))` be the `n`-point Gauss-Legendre nodes and weights on `[-1,1]`. A Duffy point and its reference weight are

```text
z_k = (1 + g_k^(n_z)) / 2,  h = 1 - z_k
(x,y,z) = (h g_i^(n_u), h g_j^(n_v), z_k)
W = (1/2) w_i^(n_u) w_j^(n_v) w_k^(n_z) h^2.
```

Use `(n_u,n_v,n_z) = (3,3,4)` for PYRA13. This gives 36 points. Use `(3,3,3)` for PYRA5. This gives 27 points. Multiply `W` by the positive `det J` of the map from this reference pyramid to the physical element. Do not add the factor `h^2` a second time. The reference weights sum to its volume `4/3`. Physical element weights sum to its volume.

The required one-dimensional data are

```text
g^(3) = (-sqrt(3/5), 0, sqrt(3/5))
w^(3) = (5/9, 8/9, 5/9)
a = sqrt((3 - 2 sqrt(6/5)) / 7)
b = sqrt((3 + 2 sqrt(6/5)) / 7)
g^(4) = (-b, -a, a, b)
w^(4) = ((18-sqrt(30))/36, (18+sqrt(30))/36,
         (18+sqrt(30))/36, (18-sqrt(30))/36).
```

After `x = h u`, `y = h v`, each PYRA13 shape function is a polynomial of degree at most `(2,2,2)` in `(u,v,h)`. The mass integrand, including `h^2`, has degree at most `(4,4,6)`. Thus `(3,3,4)` Gauss points integrate it exactly. The stiffness needs only `(3,3,3)`. The PYRA5 mass needs `(3,3,3)`.

The scratch calculation `/tmp/pyramid_integrate.py` formed the full 39 by 39 elastic stiffness matrix and the mass matrix on the affine reference pyramid. It used `E = 1` and `nu = 0.25`. The reference was a Duffy `(6,6,6)` calculation. Errors below are relative Frobenius errors.

| Element | Rule                                  | Points | Stiffness error | Mass error | Decision        |
| ------- | ------------------------------------- | ------ | --------------- | ---------- | --------------- |
| PYRA13  | Duffy `(3,3,3)`                       | 27     | `< 2e-15`       | `2.85e-2`  | Stiffness only  |
| PYRA13  | Duffy `(3,3,4)`                       | 36     | `< 1e-14`       | `< 1e-14`  | **Use for all** |
| PYRA13  | Witherden-Vincent polynomial degree 6 | 24     | `1.58e-2`       | `1.00e-2`  | Do not use      |
| PYRA5   | Duffy `(2,2,2)`                       | 8      | `< 2e-15`       | `9.45e-2`  | Stiffness only  |
| PYRA5   | Duffy `(3,3,3)`                       | 27     | `< 2e-15`       | `< 2e-15`  | **Use for all** |
| PYRA5   | Witherden-Vincent polynomial degree 4 | 10     | `1.46e-2`       | `1.70e-2`  | Do not use      |

Witherden-Vincent rules have positive weights and interior points. Their polynomial exactness does not make them exact for these rational shape functions. The tested 24-point degree 6 and 10-point degree 4 rules are less accurate than the selected Duffy rules. Sources: [Witherden and Vincent 2015](https://arxiv.org/abs/1409.1865), Table 1, and [rule data](https://people.sc.fsu.edu/~jburkardt/py_src/pyramid_witherden_rule/pyramid_witherden_rule.py). All selected Gauss points have `0 < z < 1`.

### 7.3 Recovery with a frozen boundary

There are two different goals. A conforming tetrahedralization must contain the exact boundary, but need not be Delaunay. A CDT also satisfies the constrained Delaunay condition. A frozen boundary can have the first property but not the second. Do not reject a valid final mesh only because it is not a CDT.

| Condition or method     | Consequence and use                                                                                                                                        | Source                                                                                               |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Invalid boundary        | An open, self-intersecting, non-manifold or degenerate boundary does not define a valid core. Repair or rebuild it before recovery.                        | [Shewchuk](https://people.eecs.berkeley.edu/~jrs/papers/cdtbasic.pdf), sections 2 and 4              |
| Schönhardt polyhedron   | It has no tetrahedralization with only its six vertices. Flips alone cannot succeed. Keep sufficient interior Steiner points.                              | [Shewchuk](https://people.eecs.berkeley.edu/~jrs/papers/cdtbasic.pdf), section 2                     |
| Chazelle polyhedron     | It can need many interior Steiner points. A small fixed insertion budget can fail even when a mesh exists.                                                 | [Si and Goerigk](https://www.wias-berlin.de/preprint/2190/wias_preprints_2190.pdf)                   |
| General existence       | Deciding whether a nonconvex polyhedron needs Steiner points is NP-complete. Do not use a small number of failed flips as proof that no mesh exists.       | [Ruppert and Seidel 1992](https://sites.cs.ucsb.edu/~suri/cs235/Rlist/3dTriHardness.pdf)             |
| Lawson and George flips | Use `2-3`, `3-2` and compound local flips first. They cost no point. They can stop at a local triangulation that contains no missing entity.               | [George and Borouchaki 2003](http://imr.sandia.gov/papers/abstracts/Ge286.html)                      |
| Shewchuk CDT            | An edge-protected PLC has a CDT. Recover its facets by local flips without Steiner points. This is the sufficient condition for the guaranteed CDT route.  | [Shewchuk](https://people.eecs.berkeley.edu/~jrs/papers/cdtbasic.pdf), Theorem 1 and section 7       |
| Ruppert-like protection | Split an encroached segment or protect an acute vertex. These operations normally change the boundary. In this plan, do them only in the layer rebuild.    | [Si and Gärtner](https://www.wias-berlin.de/preprint/1530/wias_preprints_1530.pdf), section 5        |
| Interior Steiner points | Insert a free point only in a valid interior cavity. This can recover more cases than flips. It gives no general CDT guarantee with a fixed boundary.      | [George, Hecht and Saltel 1991](<https://doi.org/10.1016/0045-7825(91)90017-z>)                      |
| Si and TetGen recovery  | Recover segments, then facets. Boundary Steiner points can move inward or be deleted. The final mesh need not remain a CDT.                                | [Si and Gärtner](https://www.wias-berlin.de/preprint/1530/wias_preprints_1530.pdf), sections 4 and 7 |
| TetGen `-Y`             | This suppresses exterior boundary Steiner points and permits interior points. Quality can be poor. Well-shaped, closely spaced boundary patches work best. | [TetGen manual](https://www.wias-berlin.de/software/tetgen/files/tetgen-manual.pdf), section 3.2.8   |

A segment is strongly Delaunay if it has a circumsphere that contains no other vertex inside or on itself, except its endpoints. The boundary is edge-protected when every frozen edge is strongly Delaunay. This condition is sufficient, not necessary. Test it with the Delaunay tetrahedralization and symbolic perturbation, as Shewchuk section 4 describes. A cheap sufficient test for edge `(a,b)` is

```text
|p - (a+b)/2| > |a-b|/2 for every other current vertex p.
```

This empty diametral-ball test is conservative. A new interior seed can invalidate edge protection. Check the test again after seed insertion. If every frozen edge is strongly Delaunay, use CDT facet recovery with flips. No interior point is necessary for recovery. If this test fails, use valid flips and interior cavity insertion. If they stall, use the layer rebuild on the failing edge or face. Edge protection then becomes the target of the local split. If the split limit is reached, use the collapse rule. Do not claim a general guarantee for interior seeds alone.

Every candidate in section 5 must pass these checks before it becomes the new state.

| Stage                | Required accept checks                                                                                                                                                                                                                                                    |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Boundary and rebuild | Each boundary shell is closed, oriented and two-manifold. No faces intersect except at shared entities. Layer cells pass section 2 step 6. Only the permitted flip, split or collapse changes the frozen boundary. Height `t` is unchanged at every non-collapsed vertex. |
| Core flip            | No boundary entity changes. The new tets have positive signed volumes and do not intersect. The cavity is covered once. The operation does not increase the missing constraint count. No triangle set repeats.                                                            |
| Interior point       | The point is unique and strictly inside, with clearance greater than the geometry tolerance. All new tets have positive signed volumes. Each cavity face is visible from the point. No point lies on a frozen entity.                                                     |
| Local split          | It targets a missing or not strongly Delaunay entity. It respects the two-split limit at one position. Rebuild and check the layer before the core retry. Update the global mid-edge map.                                                                                 |
| Final recovery       | Every frozen boundary vertex, edge and triangle is present exactly once. No boundary vertex moved and no boundary point was added during the core step. All tets are valid, there are no outside tets, and mesh volume equals core volume.                                |

If an operation fails a check, discard it. If the missing count does not decrease, a triangle set repeats, or the Steiner budget ends, try the next section 5 operation. If all operations fail, return the stated error with the failing position. A valid non-Delaunay mesh is an acceptable final result.

### 7.4 Y3 and Y4 validation

| Check                     | Result                                                                                                                                                                                                     | Acceptance                |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| Exact height and collapse | Each vertex that does not collapse has `h = t`. A cube has 0 pyramids. A rib thinner than `2t` is fully raw. Slot and sharp-concave-corner cells have positive `det J`. The core boundary stays unchanged. | Pass                      |
| Bracket solve             | 97 solid iterations and 125 wall iterations. The ratio is 1.289.                                                                                                                                           | Ratio below 3. Pass       |
| Thin-plate bending        | Wall tip `-0.026172559 mm`, TET10 tip `-0.025034911 mm`, signed error `4.544246 %`.                                                                                                                        | Error below 5 %. Pass     |
| Cylinder stress ratio     | Full-band mixed `2.572257`, solid `1.109862`. The 40 to 60 percent band gives mixed `1.439511`, solid `1.036595`.                                                                                          | Finite and reported. Pass |

The default settings use the bounding-box diagonal divided by 4 for `h_global`, 3 walls at 0.4 mm and 20 percent infill. The resulting wall thickness is 1.2 mm. Every application asset meshes without error. Times come from one release test.

| Asset            | Time (s) |  Nodes |  TET10 | PENTA15 | PYRA13 |
| ---------------- | -------: | -----: | -----: | ------: | -----: |
| `teardrop.stl`   |  113.465 |  1 301 |    725 |       0 |      0 |
| `bracket.stl`    |    5.269 | 36 626 | 16 699 |   2 177 |    971 |
| `cube_ascii.stl` |    0.024 |    343 |    149 |       0 |      0 |
| `cylinder.stl`   |    0.148 |    533 |    233 |       0 |      0 |
| `thin_plate.stl` |    0.482 |  6 399 |  3 952 |       0 |      0 |
| `wedge.stl`      |    0.015 |    219 |     91 |       0 |      0 |

At full collapse, the TET10 cells use the centroid material rule of `docs/design/0024-wall-prisms.md` section 2.2.
