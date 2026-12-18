# Overview

FEAther checks a 3D-printed part in the browser. The user gives an STL file, the material and print settings, the supports and the loads. The app makes a mesh, solves it, and shows the stress, the deformation and the safety factor.

## Goals

- The user can analyze a part in less than 5 minutes, without FEA knowledge.
- The app answers 3 questions: "Will it break?", "Where is it weak?" and "How much does it bend?".
- The results include the effects of the print direction, the infill and the walls.
- All computation occurs on the user's computer. The app does not send files to a server.

## Conventions

| Item       | Rule                                                                                                                                                                               |
| ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Core units | mm, N, MPa, tonne (consistent units). The UI units are in [units](../reference/units.md).                                                                                          |
| Frame      | Right-handed. In the usage frame, +Z points up and gravity points to -Z.                                                                                                           |
| Print      | The store keeps the print orientation as a rotation (`printRotation`). The print direction is the plate up axis in the part frame (`printDirection` in `src/stores/use-print.ts`). |
| Precision  | `f64` for all computations in the core. The worker sends `f32` arrays to the viewer.                                                                                               |
| State      | One shared project state in the Pinia store `src/stores/project.ts`. Each step reads and writes this state.                                                                        |

## Parts of the system

| Part                        | Code                                                                           | Doc                       |
| --------------------------- | ------------------------------------------------------------------------------ | ------------------------- |
| STL import, faces, simplify | `crates/core/src/geometry*`                                                    | [geometry](geometry.md)   |
| Volume mesh                 | `crates/core/src/mesh/`                                                        | [mesher](mesher.md)       |
| Elements, solves            | `crates/core/src/fem/`, `crates/core/src/solver/`                              | [solver](solver.md)       |
| Material model              | `crates/core/src/fem/elastic.rs`, `material.rs`                                | [materials](materials.md) |
| Derived results, export     | `src/stores/logic/safety.ts`, `src/study/vtu.ts`                               | [results](results.md)     |
| 3D view                     | `src/viewer/`                                                                  | [viewer](viewer.md)       |
| Steps, store, studies       | `src/components/`, `src/stores/`, `src/study/storage.ts`, `src/study/study.ts` | [app](app.md)             |
| Worker, threads, WASM, PWA  | `src/engine/`, `src/sw.js`                                                     | [platform](platform.md)   |

The core is a Rust crate (`crates/core`), compiled to WebAssembly. Its API is `crates/core/src/api.rs`. The app calls it in a Web Worker only.
