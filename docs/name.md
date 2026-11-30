# Name and README

## 1. Name

The name of the application is "FEAther". "FEA" means finite element analysis.

| Item                                                                                          | Rule                  |
| --------------------------------------------------------------------------------------------- | --------------------- |
| Visible text: UI, page title, metadata, error messages, README, `PLAN.md`, `docs/`            | "FEAther"             |
| Identifiers: crate names, the WASM file, the URL path `/feather/`, element ids, the repo name | No change (`feather`) |

## 2. README

1. The circled logo `public/favicon.svg`, centered, 128 px wide.
2. `# FEAther`, then a one-line tagline: finite element analysis in the browser, to test 3D printed parts.
3. A short description, with a link to the live demo <https://sphamba.github.io/feather/>.
4. A feature list: load an STL part, select the print orientation, the material, the walls and the infill, add supports and loads, make the mesh with wall prisms, solve, and show the stress, the displacement and the safety factor.
5. The sections "Use" and "Develop" as now.

## 3. Wave N1

| Content                                                              | Acceptance                                                                                                                                      |
| -------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Change the visible name of section 1. Write the README of section 2. | `grep` finds no visible "Feather" or "feather" in the UI text, the README and the docs. The identifiers do not change. vitest and vue-tsc pass. |
