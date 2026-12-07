# p-multigrid for TET10 linear elasticity in FEAther

Status: Done

## Decision summary

| Item              | Recommendation for the first version                                                                                                                                                   |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Transfer          | Use the usual \(p=1\rightarrow p=2\) interpolation. Use its transpose for residual restriction.                                                                                        |
| Supports          | Use the constrained transfer \(T=Q_fPQ_c\), not \(P\) alone. Copy the fine projector at each colocated corner to \(Q_c\).                                                              |
| Coarse matrix     | Use \(T^TAT\), assembled element by element. It is the safer choice for curved TET10 geometry.                                                                                         |
| Fine smoother     | Start with degree-2 Chebyshev smoothing and projected \(3\times3\) block Jacobi scaling. Test 2 pre-smooths and 2 post-smooths.                                                        |
| Spectral estimate | Use about 8 to 10 Lanczos/CG iterations on the symmetrically scaled, supported operator. Start with \([0.1\hat\lambda_{\max},1.1\hat\lambda_{\max}]\). Measure other values.           |
| Cycle             | Use a symmetric V-cycle. A W-cycle has a purpose only after the solver has more levels.                                                                                                |
| Coarse solve      | Reuse block-Jacobi PCG with a small iteration limit. Use flexible outer CG. Test 5, 10, and 20 inner iterations.                                                                       |
| Upgrade           | Add smoothed-aggregation AMG below TET4 when coarse PCG cost grows. Supply the six rigid-body modes as the initial near-null space. Apply \(Q_c\) to these modes and check their rank. |
| Direct solve      | Use only after symbolic factorization proves that its peak memory is safe. Do not make it the default for 100 000 to 200 000 3D coarse DOFs.                                           |
| Parallel design   | Use row-owned BSR SpMV, node-owned smoothing, and gather-based transfers. Use owner-computes-output or coloring for assembly.                                                          |
| Precision         | Keep the outer matrix, residual, solution, dots, and updates in `f64`. Treat an `f32` preconditioner as an experiment, not as a guaranteed 2x gain.                                    |

These settings are starting points. The sources do not establish one universal optimum for TET10 elasticity.

## Scope and notation

The local code has full \(3\times3\) block CSR storage, block-row SpMV, projected PCG, and projected block Jacobi. Its TET10 boundary mid-edge nodes can move onto curved geometry. The relevant files are:

- `crates/core/src/fem/assembly.rs`
- `crates/core/src/fem/supports.rs`
- `crates/core/src/solver/pcg.rs`
- `crates/core/src/mesh/tet10.rs`
- `docs/design/0003-fem-linear.md`

Use these symbols to avoid confusion between interpolation and supports:

- \(A\): the unmodified fine TET10 stiffness matrix.
- \(P\): TET4-to-TET10 interpolation.
- \(Q_f\): the block-diagonal fine support projector.
- \(Q_c\): the block-diagonal coarse support projector.
- \(T\): the constrained transfer used by multigrid.
- \(N_f\): fine DOFs, between 10 000 and 1 000 000.
- \(N_c\): TET4 coarse DOFs, approximately \(N_f/8\) to \(N_f/6\).

The target stopping tolerance is about \(10^{-5}\) relative residual. All performance tests must use the same residual definition and tolerance.

---

## 1. Transfer, Galerkin projection, and supports

### 1.1 Interpolation and restriction

For each displacement component, define

\[
(Pu_c)_i=(u_c)_i,\qquad
(Pu_c)_{ij}=\frac12\left((u_c)_i+(u_c)_j\right).
\]

Here \(i\) and \(j\) are edge endpoints, and \(ij\) is the fine mid-edge node. Use a \(3\times3\) identity block on every scalar entry. The six edge pairs follow the existing TET10 order.

This is the finite-element embedding of reference-\(P_1\) fields into reference-\(P_2\) fields. Substitution into the quadratic basis gives

\[
\sum_i u_i\lambda_i(2\lambda_i-1)
+\sum_{i<j}4\lambda_i\lambda_j\frac{u_i+u_j}{2}
=\sum_i u_i\lambda_i.
\]

Sundar, Stadler, and Biros describe this embedded-space interpolation and transpose restriction in [section 2.2 of their high-order multigrid comparison](https://ar5iv.labs.arxiv.org/html/1402.5938#S2.SS2). deal.II also distinguishes interpolation from transpose-based residual restriction in [`MGTwoLevelTransfer`](https://www.dealii.org/current/doxygen/deal.II/classMGTwoLevelTransfer.html).

Use

\[
R=P^T
\]

without supports. At a coarse corner, \(Rr_f\) contains the fine corner residual plus one half of every residual on an incident edge midpoint. Do not divide by edge valence. Do not use displacement averaging for residual restriction.

### 1.2 What the transfer reproduces

The following statements are derivations for the stated TET10 basis and geometry.

| Field or geometry                        | Result                                                                                                                 |
| ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Constant displacement on any mesh        | Reproduced exactly. Translations are exact.                                                                            |
| Affine displacement on a straight mesh   | Reproduced exactly.                                                                                                    |
| Small-strain rotation on a straight mesh | Reproduced exactly, because it is an affine field.                                                                     |
| Affine displacement on a curved edge     | Not exact in general. The error depends on the displacement of the geometric midpoint from the straight edge midpoint. |
| Small-strain rotation on a curved edge   | Not exact in general. Translations remain exact.                                                                       |
| Column rank                              | Full, because every coarse corner has an identity row.                                                                 |

Let

\[
\delta_{ij}=x_{ij}-\frac12(x_i+x_j).
\]

For \(u(x)=a+Bx\), interpolation at the physical mid node gives

\[
(Pu_c)_{ij}=a+Bx_{ij}-B\delta_{ij}.
\]

Thus \(\delta_{ij}=0\) gives exact affine reproduction. Curved geometry gives a nonzero error in general.

Interpolation changes displacement values only. It must never overwrite the CAD-projected coordinates of a fine mid-edge node.

### 1.3 Galerkin projection and TET4 rediscretization

PETSc defines the Galerkin coarse matrix as \(A_{i-1}=r_iA_ip_i\) and contrasts it with rediscretization in [`PCMGSetGalerkin`](https://petsc.org/release/manualpages/PC/PCMGSetGalerkin/).

| Property            | Galerkin \(P^TAP\)                                                                                                                 | New TET4 stiffness on corner geometry                                |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| Coarse energy       | Exactly \(u_c^TP^TAPu_c=(Pu_c)^TA(Pu_c)\).                                                                                         | Energy of a new TET4 discretization.                                 |
| Straight tetrahedra | Equals TET4 stiffness when material, geometry, and integration agree. This follows because \(P\) reproduces the affine TET4 field. | Same result under those conditions.                                  |
| Curved tetrahedra   | Retains the fine Jacobian, quadrature, and curved geometry.                                                                        | Usually replaces curved geometry with straight corner geometry.      |
| Symmetry            | Exactly symmetric in exact arithmetic.                                                                                             | Symmetric when assembled from the same elastic energy.               |
| Definiteness        | SPD on the supported space if \(A\) is SPD there and the transfer has full rank.                                                   | SPD only after all rigid modes are removed.                          |
| Setup               | Can reuse each fine \(30\times30\) element matrix. Needs local transfer products.                                                  | Needs a separate \(12\times12\) TET4 kernel and assembly.            |
| Best use            | Consistent default, especially for curved meshes.                                                                                  | Optional approximate operator for timing and robustness experiments. |

**Recommendation:** use Galerkin projection. On straight meshes, it has the TET4 operator that the proposed alternative would construct. On curved meshes, it remains consistent with the fine elastic energy.

Rediscretization can cost less in a tuned implementation. It is not variationally equivalent on curved elements. Compare it only as an approximate preconditioner, with iteration and timing measurements.

### 1.4 Supports must be part of the same transfer

Define the full-space fine operator

\[
\widetilde A_f=Q_fAQ_f+(I-Q_f).
\]

The \(I-Q_f\) part fixes eliminated DOFs. It does not remove free rigid-body modes in the supported space. The existing projected PCG works on the same admissible subspace.

In general,

\[
Q_fP\ne PQ_c.
\]

For example, let a fine edge midpoint be fixed while its two coarse endpoints are free. \(PQ_c\) can put a nonzero correction at that fixed midpoint. This violates the support condition.

Use the general construction

\[
\boxed{T=Q_fPQ_c,\qquad R=T^T}
\]

and

\[
\boxed{A_{c,Q}=T^TAT,\qquad \widetilde A_c=T^TAT+(I-Q_c)}.
\]

Then

\[
Q_fT=T,
\]

so every coarse correction is fine-admissible. Also,

\[
T^T\widetilde A_fT=T^TAT,
\]

because \(Q_fT=T\). The coarse matrix is symmetric. It is positive definite on the supported space if the supported fine problem has no free mechanism and \(T\) has full rank there.

Use the same \(T\) in all three places:

\[
r_c=T^Tr_f,\qquad
z_c\approx \widetilde A_c^{-1}r_c,\qquad
\Delta u_f=Tz_c.
\]

Do not mix \(Q_fP\) in prolongation with raw \(P^T\) in restriction. That pairing can lose symmetry.

### 1.5 Construction of \(Q_c\)

Copy the fine projector at each colocated coarse corner:

\[
Q_{c,i}=Q_{f,i}.
\]

This gives the required behavior:

| Corner condition             | Coarse projector                                                   |
| ---------------------------- | ------------------------------------------------------------------ |
| No support                   | \(I\)                                                              |
| Fixed                        | \(0\)                                                              |
| Rests on one plane           | Same local tangent projector as the fine corner                    |
| Rests on more than one plane | Same projector onto the intersection of all allowed tangent spaces |

This method preserves rotated normals exactly at corners. It does not average independent normals. Averaging normals is incorrect. Two orthogonal blocked normals must leave only one direction, not a direction tangent to their average.

The explicit \(Q_f\) in \(T\) handles fixed midpoints and curved mid-edge normals that differ from endpoint normals. It also avoids a restrictive search for a block-diagonal \(Q_c\) that satisfies \(Q_fPQ_c=PQ_c\) exactly. On a curved supported face, that alternative can remove too many coarse tangent motions.

For block Jacobi on either level, reuse the current pattern

\[
Q\left(QA_{nn}Q+I-Q\right)^{-1}Q.
\]

### 1.6 Element assembly of the coarse matrix

For element \(e\), let \(P_e\) be the \(30\times12\) vector interpolation matrix. Include the local support blocks to form

\[
T_e=Q_{f,e}P_eQ_{c,e}.
\]

Then assemble

\[
K_{c,e}=T_e^TK_eT_e.
\]

This avoids a global sparse matrix product. Compute the fine and coarse element contributions in the same setup pass when practical. Support projectors must then be available before coarse assembly.

### 1.7 Modes and consistency checks

For any coarse vector \(z\),

\[
z^T(T^TAT)z=(Tz)^TA(Tz).
\]

Therefore, \(A_{c,Q}\) has a zero mode only if \(Tz\) is a fine elastic zero mode or \(Tz=0\). On a straight unsupported mesh, all six rigid-body modes are representable. On a curved unsupported mesh, translations are exact but rotations can be lost. Adding \(I-Q_c\) does not regularize a supported rigid mechanism.

PETSc distinguishes exact null spaces from near-null spaces and supplies rigid-body modes in [`MatNullSpaceCreateRigidBody`](https://petsc.org/release/manualpages/Mat/MatNullSpaceCreateRigidBody/) and [`MatSetNearNullSpace`](https://petsc.org/release/manualpages/Mat/MatSetNearNullSpace/). Its [null-space note](https://petsc.org/release/manualpages/Mat/MatSetNullSpace/) also states the residual consistency condition for singular systems.

If admissible rigid modes remain, ordinary PCG is not a sufficient cure. Remove the known null space and choose a minimum-norm solution, or require a physically valid support.

---

## 2. Fine-level smoother

### 2.1 Comparison

| Smoother                             | Benefit                                                                                                               | Limit                                                                                    | Parallel cost                                                               | Sources                                                                                                                                                                                                              |
| ------------------------------------ | --------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Damped scalar Jacobi                 | Cheapest and simplest. Fixed linear scaling.                                                                          | Ignores all off-diagonal terms, including nodal \(x,y,z\) coupling.                      | One SpMV and one diagonal operation per sweep.                              | [MFEM Jacobi](https://github.com/mfem/mfem/blob/v4.10/linalg/solvers.hpp#L420-L435), [AMGCL relaxation](https://amgcl.readthedocs.io/en/latest/components/relaxation.html)                                           |
| \(\ell_1\)-Jacobi                    | Row absolute sums give a conservative parallel scaling.                                                               | Can over-damp. Still ignores exact nodal vector coupling.                                | Similar to scalar Jacobi.                                                   | [hypre implementation](https://github.com/hypre-space/hypre/blob/master/src/parcsr_ls/par_relax.c#L1690-L1703), [PETSc `PCJACOBI`](https://petsc.org/release/manualpages/PC/PCJACOBI/)                               |
| Damped \(3\times3\) block Jacobi     | Solves the three displacement components at each node together. Reuses the existing projected inverse blocks.         | Still ignores coupling between nodes. Needs more setup storage and small-block work.     | Independent node operations after SpMV.                                     | [PETSc `PCPBJACOBI`](https://petsc.org/release/manualpages/PC/PCPBJACOBI/)                                                                                                                                           |
| Chebyshev with one of these scalings | Gives tunable high-frequency damping with no sequential graph dependency. Fixed degree gives a fixed linear operator. | Needs a reliable spectral interval. Degree \(m\) costs about \(m\) SpMVs per invocation. | Each polynomial stage is parallel. Stages remain sequential.                | [Adams et al.](<https://doi.org/10.1016/S0021-9991(03)00194-3>), [Baker et al.](https://www.osti.gov/servlets/purl/1117969)                                                                                          |
| Gauss-Seidel                         | Often strong per sweep.                                                                                               | Sequential without coloring. Colored GS changes the ordering and needs barriers.         | One parallel set per color, with barriers and reverse-order post-smoothing. | [hypre smoother options](https://hypre.readthedocs.io/en/latest/solvers-boomeramg.html#smoother-options), [AMGCL GS implementation](https://github.com/DDemidov/amgcl/blob/master/amgcl/relaxation/gauss_seidel.hpp) |

**Recommendation:** use Chebyshev with projected \(3\times3\) block Jacobi scaling. The block treatment is natural for the existing vector layout. Test damped block Jacobi and scalar \(\ell_1\)-Jacobi at equal SpMV cost. A lower iteration count alone does not prove a faster solver.

### 2.2 Estimate the spectrum of the scaled supported operator

Let \(D\) be an invertible fixed inner scaling. On each level, let \(\widetilde A\) include the \(I-Q\) terms on constrained DOFs. For projected block Jacobi, use

\[
D_{nn}=Q_nA_{nn}Q_n+(I-Q_n).
\]

The actual block-Jacobi apply uses \(QD^{-1}Q\). Do not use the singular matrix \(QD^{-1}Q\) as \(D\) in the eigenvalue estimate. Estimate the largest eigenvalue of the symmetric matrix

\[
C=D^{-1/2}\widetilde A D^{-1/2},
\]

or of the similar matrix \(D^{-1}\widetilde A\). An equivalent implementation can restrict all operators to the supported subspace.

Do not use the raw spectrum of \(A\). Scalar, \(\ell_1\), and block scaling give different spectra. PETSc makes the same distinction for its smoothed-aggregation estimate in [`PCGAMGSetUseSAEstEig`](https://petsc.org/release/manualpages/PC/PCGAMGSetUseSAEstEig/).

| Estimate                       | Practical use                                                                                                                 | Evidence                                                                                                                                                                                                                                                                                                                                                                 |
| ------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| About 8 to 10 Lanczos/CG steps | Recommended first method for the SPD supported operator. Keep the tridiagonal Ritz estimate and apply an upper safety factor. | deal.II defaults to 8 Lanczos iterations; PETSc and hypre use 10 estimator iterations in documented configurations: [deal.II](https://www.dealii.org/current/doxygen/deal.II/structPreconditionChebyshev_1_1AdditionalData.html), [PETSc](https://petsc.org/release/manualpages/KSP/KSPCHEBYSHEV/), [hypre](https://hypre.readthedocs.io/en/latest/api-sol-parcsr.html). |
| About 10 power steps           | Simpler matrix-free estimate. It can underestimate the maximum, so retain an upper safety factor.                             | [MFEM](https://github.com/mfem/mfem/blob/v4.10/linalg/solvers.hpp#L500-L555) and [Ifpack2](https://github.com/trilinos/Trilinos/blob/master/packages/ifpack2/src/Ifpack2_Details_Chebyshev_def.hpp#L263-L320).                                                                                                                                                           |
| Row-sum or Gershgorin bound    | Cheap conservative fallback, useful before an iterative estimator exists.                                                     | [AMGCL relaxation](https://amgcl.readthedocs.io/en/latest/components/relaxation.html).                                                                                                                                                                                                                                                                                   |

Run the Lanczos/CG recurrence to estimate eigenvalues. Do not interpret an ordinary CG residual as an eigenvalue estimate.

### 2.3 The quoted intervals are library choices, not one standard

| Library or application  | Documented setting                                                                                                                                                                                                                                                                                                                       |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| PETSc Chebyshev         | \([0.1\,\mathrm{maxest},1.1\,\mathrm{maxest}]\). The lower bound targets smoothing, not the true minimum eigenvalue. [Source](https://petsc.org/release/manualpages/KSP/KSPChebyshevEstEigSet/).                                                                                                                                         |
| MFEM native smoother    | \([0.3\hat\lambda_{\max},1.2\hat\lambda_{\max}]\). [Source](https://github.com/mfem/mfem/blob/v4.10/linalg/solvers.cpp#L552-L560).                                                                                                                                                                                                       |
| deal.II                 | `smoothing_range = r` gives \([\lambda_{\max}/r,\lambda_{\max}]\), with \(r\) between 5 and 20 suggested for smoothing. Its safety factor default is 1.2, not 1.1. [Source](https://www.dealii.org/current/doxygen/deal.II/structPreconditionChebyshev_1_1AdditionalData.html).                                                          |
| hypre ParCSR Chebyshev  | Order 2 and ratio 0.3 by default. Its detailed formula gives \([0.33\hat\lambda_{\max},1.1\hat\lambda_{\max}]\) when the minimum estimate is zero. [API](https://hypre.readthedocs.io/en/latest/api-sol-parcsr.html), [formula](https://github.com/hypre-space/hypre/blob/master/src/parcsr_ls/par_cheby_setup.c#L169-L180).             |
| libCEED solid mechanics | Degree-3 Chebyshev/Jacobi. Its implementation uses \([0.1\hat\lambda_{\max},1.1\hat\lambda_{\max}]\) and 3 pre/post-smoothing iterations. [Guide](https://libceed.readthedocs.io/en/latest/examples/solids/index.html#on-algebraic-solvers), [source](https://github.com/CEED/libCEED/blob/main/examples/solids/elasticity.c#L510-L562). |
| AMGCL                   | Degree 5, lower ratio \(1/30\), and Gershgorin estimation by default. These are not TET10 recommendations. [Source](https://amgcl.readthedocs.io/en/latest/components/relaxation.html).                                                                                                                                                  |
| MueLu through Ifpack2   | Eigenvalue ratio 30, upper factor 1.1, and 10 power iterations in the underlying defaults. [Source](https://github.com/trilinos/Trilinos/blob/master/packages/ifpack2/src/Ifpack2_Details_Chebyshev_def.hpp#L263-L320).                                                                                                                  |

For FEAther, start with

\[
[\lambda_{\rm lo},\lambda_{\rm hi}]
=[0.1\hat\lambda_{\max},1.1\hat\lambda_{\max}].
\]

This choice matches PETSc Chebyshev and libCEED solid mechanics. Also test a lower ratio of 0.3. The lower end selects the part of the spectrum that the smoother damps. It is not an estimate of the smallest eigenvalue. This smoothing interval does not prove that the operator is a full approximate inverse of \(A\).

### 2.4 Degree and pre/post-smoothing counts

| Setting                  | Evidence or purpose                                                                                                                                                                                                                                      |
| ------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Degree 2, 2 pre + 2 post | Recommended first benchmark. Brown et al. use degree 2 in solid-mechanics \(p\)-multigrid. [Paper](https://arxiv.org/html/2204.01722v3).                                                                                                                 |
| Degree 3, 3 pre + 3 post | libCEED solid-mechanics configuration. More expensive per V-cycle. [Source](https://libceed.readthedocs.io/en/latest/examples/solids/index.html#on-algebraic-solvers).                                                                                   |
| 1 pre + 1 post           | Common library cycle default, including MFEM and hypre. Less work, but not enough for every spectrum. [MFEM](https://github.com/mfem/mfem/blob/v4.10/fem/multigrid.cpp#L13-L31), [hypre](https://hypre.readthedocs.io/en/latest/solvers-boomeramg.html). |
| PETSc generic PCMG       | 2 pre + 2 post by default, but its generic inner PC is SOR unless changed. Do not quote this as a Jacobi/Chebyshev default. [Source](https://github.com/petsc/petsc/blob/v3.26.1/src/ksp/pc/impls/mg/mg.c#L403-L450).                                    |

Compare degree 1, 2, and 3 with 1/1 and 2/2 smoothing. Select by total solve time, setup time, and robustness. There is no sourced universal TET10 optimum.

### 2.5 Reported \(p=2\rightarrow p=1\) elasticity results

The search found no source that directly compares static TET10 linear elasticity, Galerkin \(p\)-multigrid PCG, and block-Jacobi PCG at a common tolerance.

| Source and problem                                                                                                                                                                         | Measurement                                                                                                                   | Why it is not a FEAther prediction                                                                                |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Brown et al., \(Q_2\rightarrow Q_1\) Neo-Hookean hexahedra, degree-2 Chebyshev/Jacobi, relative natural-norm tolerance \(10^{-3}\). [Table III](https://arxiv.org/html/2204.01722v3#S5.T3) | For thicknesses 0.2 and 0.05: Cholesky coarse solve gave 8 and 52 PCG iterations; hypre gave 19 and 74; GAMG gave 12 and 105. | Finite strain and hexahedral elements. Strong geometry dependence. No matching Jacobi-PCG baseline.               |
| Weber et al., quadratic tetrahedra in dynamic co-rotational elasticity. [Paper](https://doi.org/10.2312/vriphys.20141223)                                                                  | Gargoyle: 7 multigrid cycles versus 135 comparison CG iterations to \(10^{-3}\).                                              | Dynamic \(M+\Delta t^2K\), rediscretized levels, standalone multigrid, and unspecified comparison preconditioner. |
| Thompson, Brown, and He, idealized 3D linear-elasticity local Fourier analysis. [Table 9](https://ar5iv.labs.arxiv.org/html/2108.01751#S4.T9)                                              | Exact-coarse two-grid factors 0.815, 0.521, 0.321, and 0.204 for Chebyshev orders 1 to 4.                                     | Predicted contraction factors for an idealized tensor-product setting, not TET10 PCG counts.                      |

These data support a benchmark, not a promised iteration count.

---

## 3. Coarse-level solver

### 3.1 Options

| Coarse method                               | Advantages                                                                                     | Costs and risks                                                                                          | Outer iteration requirement                                                                              | Decision                                                |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| Block-Jacobi PCG                            | Reuses existing kernels. Low extra memory. Parallel SpMV and node solves.                      | Coarse conditioning still grows under mesh refinement. Inner PCG is nonlinear in its RHS.                | Use flexible CG, even with a fixed inner iteration count.                                                | **First version.** Test 5, 10, and 20 inner iterations. |
| Fixed coarse Jacobi or Chebyshev polynomial | Simple fixed linear apply. No inner Krylov method.                                             | May need many steps for an accurate coarse correction. Positivity still needs a safe spectrum and cycle. | Ordinary PCG is possible if the whole cycle is fixed linear SPD.                                         | Best alternative if flexible CG is not available.       |
| Six-mode SA-AMG                             | Adds an algebraic hierarchy below TET4. Can make coarse correction much more scalable.         | More setup, memory, code, and sparse matrix products.                                                    | Ordinary PCG is possible with a fixed symmetric SPD hierarchy. Use FCG for adaptive or nonlinear cycles. | **Scaling upgrade.**                                    |
| Geometric \(h\)-multigrid                   | Efficient when a nested mesh hierarchy already exists.                                         | No hierarchy is available in the unstructured source mesh.                                               | Depends on cycle.                                                                                        | Not used.                                               |
| Sparse direct Cholesky                      | Fixed linear solve after factorization. Strong for small difficult problems and repeated RHSs. | Fill, setup, triangular solves, and memory can dominate at 100 000 to 200 000 3D DOFs.                   | Ordinary PCG is valid for a fixed exact SPD factorization.                                               | Optional only after a symbolic memory check.            |

The absence of a geometric hierarchy does not prevent p-multigrid or AMG. PETSc [`PCMG`](https://petsc.org/release/manualpages/PC/PCMG/) accepts supplied transfer operators. [`PCGAMG`](https://petsc.org/release/manualpages/PC/PCGAMG/) builds algebraic levels without geometric grids.

### 3.2 Fixed-count coarse PCG still needs flexible outer CG

This point is easy to get wrong. One unpreconditioned CG step from zero gives

\[
\mathcal B_c(r)=\frac{r^Tr}{r^TA_cr}\,r.
\]

The scale depends on \(r\), so this is not a fixed matrix times \(r\). More PCG steps and an inner fixed preconditioner do not remove RHS-dependent recurrence coefficients. A fixed iteration count prevents variable stopping, but it does not make PCG a fixed linear operator.

[PETSc `PCKSP`](https://petsc.org/release/manualpages/PC/PCKSP/) explicitly calls an inexact inner Krylov solve a generally nonlinear preconditioner and recommends a flexible outer method. [PETSc `KSPFCG`](https://petsc.org/release/manualpages/KSP/KSPFCG/) permits nonlinear preconditioning but still requires an SPD system matrix.

Use a flexible CG implementation, such as Notay FCG. [Notay's paper](https://doi.org/10.1137/S1064827599362314) gives the algorithm. A truncated FCG(1) uses less history but is not full FCG. Test its stability and retain more directions if needed.

If keeping the current outer PCG is more important, replace coarse PCG with a fixed block-Jacobi or Chebyshev polynomial operation. Do not label fixed-count PCG as fixed linear SPD.

### 3.3 SA-AMG below TET4

Use the initial six rigid-body near-null-space modes: three translations and three infinitesimal rotations. With centered and scaled coordinates, a local basis is

\[
\begin{bmatrix}
1&0&0&0&-z&y\\
0&1&0&z&0&-x\\
0&0&1&-y&x&0
\end{bmatrix}.
\]

Center and scale the coordinates to improve the basis conditioning. Apply \(Q_c\) to the basis for the supported problem. Check its rank. A projected mode is not automatically still an exact rigid-body mode. On curved Galerkin coarse operators, use the six fields as a near-null basis, not as a claim of six exact zero modes.

The minimal hierarchy steps are:

1. Form a strength graph on physical nodes.
2. Build connected aggregates and repair isolated nodes.
3. Form local tentative prolongators from the rigid-body basis with rank-safe local QR.
4. Smooth the tentative prolongator with a damped Jacobi step.
5. Use \(R=P^T\) and form Galerkin products.
6. Propagate the near-null basis to the next level.
7. Stop at a small bottom solve or when coarsening stalls.

AMGCL documents its aggregation and prolongator formula in [coarsening](https://amgcl.readthedocs.io/en/latest/components/coarsening.html). PETSc recommends block and near-null-space information for elasticity in [`PCGAMG`](https://petsc.org/release/manualpages/PC/PCGAMG/). MueLu describes tentative prolongation, smoothing, and Galerkin products in its [transfer tutorial](https://muelu.github.io/pages/muelu_factories_for_transfer_operators.html). hypre documents nodal and rigid-body options in [BoomerAMG](https://hypre.readthedocs.io/en/latest/solvers-boomeramg.html).

A useful AMGCL elasticity example has 81 657 rows and reports the following results. These are native AMGCL results, not WASM predictions.

| Setup                   | Iterations | Solve time | AMG memory |
| ----------------------- | ---------: | ---------: | ---------: |
| Scalar aggregation      |        698 |    9.472 s |    70.09 M |
| Nodal block aggregation |        197 |    3.180 s |    92.40 M |
| Six rigid-body modes    |         63 |    1.196 s |   132.15 M |

Source: [AMGCL near-null-space tutorial](https://amgcl.readthedocs.io/en/latest/tutorial/Nullspace.html). The example shows a large convergence gain and a memory increase. It is evidence for six modes, not proof of uniform mesh-independent convergence.

### 3.4 Sparse Cholesky memory

Dense storage exceeds the target WebAssembly memory limit at the target sizes. An \(N\times N\) `f64` dense matrix needs 80 GB at \(N=100{,}000\) and 320 GB at \(N=200{,}000\).

Sparse Cholesky avoids dense storage, but 3D fill remains large. Classical regular-grid nested-dissection scaling is \(O(N^{4/3})\) factor storage and \(O(N^2)\) factorization work. See [George, 1973](https://doi.org/10.1137/0710032). Unstructured meshes and orderings change the constants.

A lower bound for persistent factor storage is approximately

\[
(8+4)\,\operatorname{nnz}(L)\ \text{bytes}
\]

for `f64` values and 32-bit indices. Add symbolic data, frontal workspace, original matrices, and solver vectors. For scale, 50 million factor entries need about 600 MB before workspace. Two hundred million entries need about 2.4 GB before workspace.

These are formulas, not predictions of the fill of FEAther meshes. Run symbolic factorization first. Reject the direct path if its predicted peak is unsafe. Standard 32-bit WebAssembly linear memory has a 4 GiB address limit, and browsers can impose lower allocation limits. See [MDN `WebAssembly.Memory`](https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/Memory/Memory).

CHOLMOD and MUMPS show why efficient large direct solvers use ordering, symbolic analysis, supernodes or fronts, and parallel dense kernels: [CHOLMOD guide](https://github.com/DrTimothyAldenDavis/SuiteSparse/blob/dev/CHOLMOD/Doc/CHOLMOD_UserGuide.pdf), [MUMPS guide](https://mumps-solver.org/doc/userguide_5.9.2.pdf). These are not small pure-Rust browser dependencies.

### 3.5 Pure-Rust crates

Crate status changes quickly. The following are candidates for evaluation, not unconditional recommendations.

| Crate                                                                                 | Relevant capability                                                                                                                                               | Assessment for FEAther                                                                                                              |
| ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| [`faer`](https://docs.rs/faer/latest/faer/)                                           | Rust sparse Cholesky with simplicial and supernodal methods and AMD ordering. [Cholesky API](https://docs.rs/faer/latest/faer/sparse/linalg/cholesky/index.html). | Best candidate for a small, memory-gated direct experiment. Verify browser-WASM build, peak memory, and speed on real meshes first. |
| [`kryst`](https://github.com/tmathis720/kryst)                                        | Emerging Rust Krylov and AMG implementation, including aggregation options and near-null-space support.                                                           | Timebox an evaluation behind the coarse-solver interface. No documented browser-WASM or target TET4 validation was found.           |
| [`hydroplane-solvers`](https://docs.rs/hydroplane-solvers/latest/hydroplane_solvers/) | Compact experimental solver library with AMG-related code.                                                                                                        | Possible reference code. Too new to treat as a mature, independently validated dependency.                                          |
| [`sprs-ldl`](https://docs.rs/sprs-ldl/latest/sprs_ldl/)                               | Sparse \(LDL^T\) and triangular solves.                                                                                                                           | Possible small reference solver. Some ordering features use native libraries. Not the preferred large 3D option.                    |

The search found no mature, independently validated, pure-Rust, browser-WASM SA-AMG package that is suitable for unconditional adoption in this use.

### 3.6 Size of a minimal SA-AMG implementation

This is an engineering estimate, not a sourced measurement. Assume that BSR storage, SpMV, vector operations, transfer, and PCG already exist.

| Component                                                | Approximate new Rust lines |
| -------------------------------------------------------- | -------------------------: |
| Nodal strength, aggregation, and orphan repair           |                 400 to 700 |
| Six-mode basis, local QR, rank handling, and propagation |                 300 to 600 |
| Tentative and smoothed interpolation                     |                 250 to 450 |
| Sparse transpose and Galerkin products                   |               700 to 1 200 |
| Level storage, smoothers, V-cycle, and workspaces        |                 400 to 700 |
| Bottom solver, limits, and diagnostics                   |                 300 to 600 |
| **Core subtotal**                                        |         **2 350 to 4 250** |
| Unit, rigid-mode, symmetry, and scaling tests            |             1 000 to 2 000 |

A maintainable first SA-AMG is therefore about **3 000 to 5 000 core lines plus 1 000 to 2 000 test lines**. Reliable existing sparse matrix products can remove about 700 to 1 200 lines.

A research prototype can be smaller. It can omit MPI, adaptive null-space discovery, energy-minimizing interpolation, K-cycles, ILU, and aggressive coarsening. It must not omit rank-safe basis handling, orphan handling, Galerkin operators, fixed symmetric cycles for PCG, or complexity limits.

### 3.7 Upgrade path

1. **V1:** Galerkin two-level V-cycle, fine Chebyshev/block smoother, coarse block-Jacobi PCG, and flexible outer CG.
2. **V1 alternative:** fixed polynomial coarse correction and ordinary outer PCG.
3. **V1.5:** optional `faer` direct solve for small coarse matrices after symbolic memory approval.
4. **V2:** evaluate `kryst`, then add a six-mode SA-AMG hierarchy if the dependency does not meet the WASM and robustness requirements.
5. **V3:** add a direct bottom solve, better aggregate repair, and parallel setup only after measurements justify them.

---

## 4. V-cycles, W-cycles, symmetry, and flexibility

### 4.1 Cycle choice

| Cycle                                               | Work pattern                                                                       | Use in FEAther                                                                        |
| --------------------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| V-cycle                                             | Visits each coarser level once. Usually the cheapest apply.                        | Use for the first version. It is also the default in common AMG libraries.            |
| W-cycle                                             | Visits each coarser level twice. More work, sometimes better coarse-error removal. | Test only after an AMG hierarchy exists and measurements show weak coarse correction. |
| Two-level V-cycle with exact or direct coarse solve | Has only fine and coarse levels.                                                   | There is no recursive coarse branch in which a W-cycle could differ.                  |

For level cost \(C_\ell=O(N_\ell)+\gamma C_{\ell+1}\), \(\gamma=1\) is a V-cycle and \(\gamma=2\) is a W-cycle. With \(N_{\ell+1}\approx N_\ell/q\), cost is controlled when \(\gamma/q<1\). Equality gives a logarithmic factor. These are standard multigrid recurrence results in [Briggs, Henson, and McCormick](https://doi.org/10.1137/1.9780898719505).

MueLu defaults to V in its [cycle documentation](https://raw.githubusercontent.com/trilinos/Trilinos/develop/packages/muelu/doc/UsersGuide/options_general.tex). hypre also defaults to V and gives parallel scaling cautions for W-cycles in [BoomerAMG](https://hypre.readthedocs.io/en/latest/solvers-boomeramg.html#special-amg-cycles).

A W-cycle does not repair a nonsymmetric smoother or a nonlinear coarse PCG solve.

### 4.2 Requirements for ordinary PCG

Ordinary PCG needs one fixed linear SPD preconditioner. PETSc states its matrix and preconditioner definiteness requirements in [`KSPCG`](https://petsc.org/release/manualpages/KSP/KSPCG/).

The standard symmetric cycle needs all of these properties:

1. Use \(R=T^T\).
2. Use the Galerkin pair \(A_{c,Q}=T^TAT\).
3. Keep the degree, coefficients, damping, and level operators fixed during the outer solve.
4. Use adjoint post-smoothers in reverse order.
5. Use a fixed SPD coarse correction.
6. Preserve positive definiteness, not just symmetry.

If pre-smoothers are \(S_1,S_2,\ldots,S_k\), post-smoothers must be

\[
S_k^T,S_{k-1}^T,\ldots,S_1^T.
\]

The same pre/post count alone is not enough. Forward Gauss-Seidel on both sides is not symmetric. Use forward before and backward after, or a self-adjoint polynomial smoother. hypre documents this forward/backward pairing in [Boomer AMG smoother options](https://hypre.readthedocs.io/en/latest/solvers-boomeramg.html#smoother-options). MueLu gives the transpose and Galerkin conditions in its [multigrid introduction](https://raw.githubusercontent.com/trilinos/Trilinos/develop/packages/muelu/doc/UsersGuide/multigrid.tex).

For one pre-smoother \(S\), its adjoint post-smoother, and coarse correction \(B_c\), the two-grid preconditioner is

\[
B=(S+S^T-S^T\widetilde AS)
+(I-S^T\widetilde A)TB_cT^T(I-\widetilde AS).
\]

The second term is positive semidefinite when \(B_c\) is SPD. The smoother contribution must also be positive. For damped Jacobi \(S=\omega D^{-1}\), a sufficient condition is

\[
0<\omega<\frac{2}{\rho(D^{-1}\widetilde A)}.
\]

A bad spectral upper estimate can therefore create an unsafe or indefinite cycle. PETSc discusses bad Chebyshev estimates and definite preconditioning in its [GAMG smoother notes](https://petsc.org/release/manual/ksp/#sec-amg).

For each fixed linear candidate, test \(y^T(Mx)= (My)^Tx\) and \(x^TMx>0\) on several fixed test vectors. Use a tolerance that matches the working precision. These tests do not replace an SPD proof. They can detect incorrect transfer pairs and smoother order. Also require finite positive residual-preconditioner and search-direction curvature values during each solve.

### 4.3 When flexible CG is needed

| Preconditioner behavior                                              | Outer method                                                              |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| Exact direct coarse solve, fixed symmetric cycle                     | Ordinary PCG                                                              |
| Fixed SPD Jacobi or Chebyshev polynomial coarse correction           | Ordinary PCG is possible                                                  |
| Coarse PCG with tolerance-based early exit                           | Flexible CG                                                               |
| Coarse PCG with a fixed number of iterations                         | Flexible CG, because PCG is nonlinear in its RHS                          |
| History-dependent coarse initial guess or adaptive hierarchy rebuild | Flexible CG or another flexible method                                    |
| Adaptive residual-dependent damping or polynomial degree             | Flexible CG                                                               |
| Fixed `f32` precision schedule                                       | FCG is not automatically required. Test PCG stability and true residuals. |
| Adaptive precision, stochastic rounding, or changing coarse behavior | Flexible CG is the safer choice                                           |

[PETSc `PCMG`](https://petsc.org/release/manualpages/PC/PCMG/) also warns about Krylov smoothers and flexible outer methods. Oo and Vogel give an alternative high-precision outer iterative-refinement design for low-precision multigrid in [this mixed-precision study](https://arxiv.org/abs/2007.07539).

FCG is not a cure for an arbitrary nonsymmetric or indefinite operator. The outer supported stiffness must remain SPD.

---

## 5. Later parallelization and mixed precision

### 5.1 Kernel design

Use owner-computes-output wherever possible. Keep accumulation local and in a fixed order.

| Kernel                       | Parallel method                                                                                                            | Care needed                                                                                                                        | Sources                                                                                                                                                                              |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| BSR SpMV                     | Partition whole \(3\times3\) block rows. Each worker reads shared \(x\) and writes its own output block.                   | Balance by stored blocks. Do not split one row across workers unless a reduction is acceptable.                                    | [PETSc BAIJ](https://petsc.org/release/manualpages/Mat/MatCreateBAIJ/), [cuSPARSE BSR](https://docs.nvidia.com/cuda/cusparse/index.html#bsrmv)                                       |
| Projected block Jacobi       | One independent node per task after residual formation.                                                                    | Keep fixed inverse blocks and separate buffers where required.                                                                     | Node independence follows from the operator.                                                                                                                                         |
| Chebyshev                    | Parallel SpMV, block solve, and vector updates in each stage.                                                              | Stages are sequential. Spectral-estimation dots need reductions.                                                                   | [AMGCL Chebyshev](https://amgcl.readthedocs.io/en/latest/components/relaxation.html#chebyshev)                                                                                       |
| Prolongation \(T\)           | Independent fine-corner and fine-edge gathers. Apply \(Q_f\) by node.                                                      | Each fine node has one owner and one output.                                                                                       | [Sundar et al.](https://ar5iv.labs.arxiv.org/html/1402.5938#S2.SS2)                                                                                                                  |
| Restriction \(T^T\)          | Each coarse corner gathers its fine corner residual and incident mid-edge residuals in fixed order. Apply \(Q_c\) by node. | A direct edge scatter would race on coarse endpoints. Use a gather or a deterministic reduction.                                   | [MFEM `Mult` and `MultTranspose`](https://github.com/mfem/mfem/blob/master/linalg/operator.hpp)                                                                                      |
| Coarse Galerkin assembly     | Compute local \(T_e^TK_eT_e\) products independently.                                                                      | Global scatter has write conflicts. Use row-owned assembly, ordered copies, per-thread triplets with a merge, or element coloring. | [PETSc `MatPtAP`](https://petsc.org/release/manualpages/Mat/MatPtAP/), [deal.II WorkStream](https://www.dealii.org/current/doxygen/deal.II/group__threads.html)                      |
| New TET4 assembly, if tested | Compute local \(12\times12\) matrices independently.                                                                       | Same global scatter problem as Galerkin assembly.                                                                                  | [deal.II shared-memory assembly](https://www.dealii.org/current/doxygen/deal.II/group__threads.html)                                                                                 |
| Gauss-Seidel                 | Color the nodal graph. Run independent nodes within a color in parallel.                                                   | Colors have barriers. Use reverse color order after the solve for symmetry. Colored GS differs from lexicographic GS.              | [AMGCL GS](https://github.com/DDemidov/amgcl/blob/master/amgcl/relaxation/gauss_seidel.hpp), [hypre](https://hypre.readthedocs.io/en/latest/solvers-boomeramg.html#smoother-options) |
| Dots and norms               | Fixed logical partitions, ordered partial sums, and a fixed merge order.                                                   | Do not merge in worker-completion order. Small coarse levels can be faster serially.                                               | [OpenMP reduction reproducibility](https://www.openmp.org/spec-html/5.0/openmpsu107.html)                                                                                            |
| Sparse Cholesky              | Elimination-tree or frontal task parallelism with dense supernodes.                                                        | Much more complex than row loops. Triangular solves also have dependencies.                                                        | [CHOLMOD guide](https://github.com/DrTimothyAldenDavis/SuiteSparse/blob/dev/CHOLMOD/Doc/CHOLMOD_UserGuide.pdf)                                                                       |

Element coloring is simple but reduces available parallelism and needs one barrier per color. Owner-computes-row with deterministic gathers gives more regular writes. Per-thread triplets need extra memory and a merge. Select with measurements.

WASM threads have integer atomic read-modify-write instructions, not direct floating-point atomic addition. See the [WASM atomic instruction list](https://webassembly.github.io/threads/core/syntax/instructions.html). Avoid schedule-dependent floating-point accumulation. Browser shared memory also needs workers and cross-origin isolation. See [MDN `SharedArrayBuffer`](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/SharedArrayBuffer) and the [wasm-bindgen parallel example](https://rustwasm.github.io/docs/wasm-bindgen/examples/raytrace.html).

### 5.2 `f32` preconditioner inside `f64` PCG

Keep these in `f64`:

- fine \(Ap\);
- solution, residual, search directions, and vector updates;
- dots and norms;
- orthogonalization in FCG;
- final true projected residual.

The fine smoother, transfer workspaces, coarse operators, and coarse preconditioner are candidates for `f32`.

| Effect              | Expected result                                                                                                                                                                                                 |
| ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Block value storage | One \(3\times3\) block changes from 72 bytes to 36 bytes. Indices and other arrays do not shrink.                                                                                                               |
| Whole solver memory | Does not halve. The required `f64` fine matrix and outer vectors remain. A duplicate `f32` matrix can increase total storage.                                                                                   |
| SIMD                | WebAssembly 128-bit SIMD has four `f32` lanes or two `f64` lanes. This is an arithmetic ceiling, not a 2x application guarantee. [Rust WASM intrinsics](https://doc.rust-lang.org/core/arch/wasm32/index.html). |
| Accuracy            | `f32` preconditioning mainly changes correction quality. It can increase iterations. It does not automatically impose an `f32` final-residual floor when the outer residual is `f64`.                           |
| Robustness          | Rounded operators can lose favorable spectral behavior in adverse conditioning. Check finite values, curvature, and the `f64` true residual.                                                                    |

Binary32 unit roundoff is approximately \(5.96\times10^{-8}\); see the precision table in [Oo and Vogel](https://arxiv.org/html/2007.07539#S1.T1). This does not say that an `f32` preconditioner limits the final residual to that value.

A mixed-precision block-Jacobi PCG study on large diffusion systems reports about 1.3x to 1.5x speedups and, in some tests, approximately 11% to 14% more iterations. See [this performance section](https://arxiv.org/html/2407.15973v3#S4.SS3). The problem and platform differ from FEAther. Use this only as evidence that bandwidth gains and iteration losses must be measured together.

**Recommendation:** postpone `f32` until the `f64` two-level solver is correct. Benchmark three forms: full `f64`, `f32` storage with `f64` arithmetic, and a primarily `f32` preconditioner with `f64` outer operations. Prefer an `f32` variant only if total time or peak memory improves without loss of robustness.

---

## 6. Expected gain over block-Jacobi PCG

### 6.1 Available quantitative evidence

| Study                                                    | Reported result                                                                                                                                                               | Applicability                                                                                                                                                                                                                            |
| -------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Weber et al., dynamic co-rotational quadratic tetrahedra | Solve acceleration 1.72x on Bunny and 2.48x on Gargoyle. Gargoyle had 87 654 DOFs. Gargoyle took 7 MG cycles and the comparison solver took 135 CG iterations to \(10^{-3}\). | Closest element order and element type, but a different dynamic matrix, standalone MG, rediscretization, and an unidentified CG preconditioner. [Paper](https://diglib.eg.org/bitstreams/1ea2af2c-1aec-4569-9efe-1e86cd9b5f81/download). |
| Brown et al., \(Q_2\) hyperelasticity                    | 8 to 105 outer iterations in Table III, depending on coarse solver and element stretching.                                                                                    | Shows the value and sensitivity of the coarse solve. It is not a Jacobi baseline comparison. [Source](https://arxiv.org/html/2204.01722v3#S5.T3).                                                                                        |
| AMGCL 3D elasticity tutorial                             | 197 iterations with nodal aggregation and 63 with six rigid modes. Solve time changed from 3.180 s to 1.196 s.                                                                | Supports the SA-AMG upgrade, not the first two-level speedup. [Source](https://amgcl.readthedocs.io/en/latest/tutorial/Nullspace.html).                                                                                                  |

These studies do not give a defensible direct speedup forecast for FEAther. The elements, supports, baselines, tolerances, and platforms differ.

### 6.2 Cost model for local measurements

For a tetrahedral mesh,

\[
N_f=3(|V|+|E|),\qquad N_c=3|V|.
\]

The DOF ratio is mesh-dependent. It is not the fixed tensor-product \(Q_2/Q_1\) ratio.

Measure the speedup as

\[
S=\frac{T_{{\rm setup},J}+n_Jc_J}
{T_{{\rm setup},MG}+n_{MG}c_{MG}}.
\]

Here \(n\) is outer iteration count and \(c\) is measured apply cost. A first cost model for one p-multigrid V-cycle is

\[
c_{MG}\approx c_{{\rm SpMV},f}
+d(s_{\rm pre}+s_{\rm post})
 (c_{{\rm SpMV},f}+c_{D^{-1}})
+c_R+c_P+c_{\rm coarse}+c_{\rm vectors}.
\]

Here \(d\) is the Chebyshev degree. This model uses \(d\) SpMVs for each Chebyshev invocation. For degree 2 with 2 pre and 2 post invocations, the smoothing term contains about eight fine SpMVs. Count any optimized residual or correction SpMV separately. Add the outer PCG SpMV separately when comparing with a Jacobi-PCG iteration. The coarse solve can contain many smaller SpMVs.

### 6.3 Benchmark needed before adoption

Use the same fine matrix, support projectors, starting vector, and \(10^{-5}\) relative-residual test for all variants.

| Measurement      | Required variants                                                                                                              |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| Outer iterations | Existing block-Jacobi PCG; two-level FCG with coarse PCG; fixed-polynomial two-level PCG                                       |
| Total solve time | Include setup and all applies                                                                                                  |
| Apply cost       | Fine SpMV, smoother, \(T\), \(T^T\), and coarse solve separately                                                               |
| Coarse work      | Inner iterations and coarse SpMV count                                                                                         |
| Robustness       | Good and distorted tetrahedra, near-incompressible material, Fixed and rotated Rests-on supports, straight and curved geometry |
| Memory           | Hierarchy, eigenestimate, FCG history, and temporary assembly storage                                                          |
| Scaling          | Representative sizes from 10 000 toward 1 000 000 DOFs                                                                         |

Record outer iterations and total time. Do not tune only for fewer iterations.

A p-multigrid preconditioner should reduce outer iterations most when low-order elastic error dominates block-Jacobi PCG convergence. Its wall-clock gain is unproven until the extra smoothing and coarse work are measured. The strongest expected long-term scaling improvement comes from adding SA-AMG below TET4, not from assuming that a fixed small number of coarse block-Jacobi PCG steps will remain sufficient on every mesh.

---

## Final recommendation

Build the mathematically simple two-level kernel first:

\[
T=Q_fPQ_c,\qquad R=T^T,\qquad A_{c,Q}=T^TAT.
\]

Use element-wise Galerkin assembly. Use degree-2 Chebyshev smoothing with projected \(3\times3\) block Jacobi and a symmetric \(V(2,2)\) cycle. Estimate the scaled supported spectrum with about 8 to 10 Lanczos steps.

Use coarse block-Jacobi PCG and flexible outer CG for the first working version. Start the inner-count study at 5, 10, and 20. If ordinary PCG must remain unchanged, use a fixed SPD polynomial coarse correction instead of PCG.

Measure against the existing block-Jacobi PCG at \(10^{-5}\). Add six-rigid-body-mode SA-AMG when coarse work or coarse conditioning becomes the bottleneck. Keep direct Cholesky behind a symbolic memory gate. Design every hot loop around row or node ownership so the solver can later use WASM threads without a change of algorithm.
