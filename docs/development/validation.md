# Validation

The validation cases compare the solver with analytical and reference values on a series of finer meshes. The case design and its reasons are in [design 0033](../design/0033-validation.md). The results are in the report page `validation_report.html`.

## Run

| Command                                                                                 | Function                                       |
| --------------------------------------------------------------------------------------- | ---------------------------------------------- |
| `pnpm validation`                                                                       | Run all the cases to `validation/results.json` |
| `cargo run --release -p feather-validation -- --case <id> --levels <k> --family <name>` | Run one case, fewer levels or one family       |

The run has no random input, and the thread count does not change the meshes. There is no pass or fail limit, and CI does not run the cases.

## Files

| Path                       | Content                                                              |
| -------------------------- | -------------------------------------------------------------------- |
| `validation/src/main.rs`   | Case runner and its options                                          |
| `validation/src/meshes.rs` | Hand-built meshes, the 4 cell patterns, the mesh from the app mesher |
| `validation/src/cases/`    | One file for each physics                                            |
| `validation/results.json`  | The committed results. Commit it again only when the solver changes. |
| `validation/report/`       | The Vue report page. It imports `results.json` at build time.        |
