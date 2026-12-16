# Validation

The validation cases compare the solver with analytical and reference values on a series of finer meshes. The case design and its reasons are in [design 0033](../design/0033-validation.md). The results are in the report page `validation_report.html`.

## Run

| Command                                                                                 | Function                                                                                        |
| --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `cargo run --release -p feather-validation -- --quick`                                  | Quick run: the first (coarsest) level of all cases, less than 1 min. CI runs it                 |
| `pnpm validation`                                                                       | Full run: all the levels of all the cases to `validation/results.json`, approximately 2.5 hours |
| `cargo run --release -p feather-validation -- --case <id> --levels <k> --family <name>` | Run one case, fewer levels or one family                                                        |
| `cargo run --release -p feather-validation -- --case <id> --family <name> --level <n>`  | Run only the level n (1, 2, 4 or 8), also a level that the full run does not run                |

The run has no random input, and the thread count does not change the meshes.

## Error limits

Each quantity has an error limit (`limit` in `validation/src/cases/*.rs`) for the first level of each family. Each run, quick or full, checks this level. It prints each error above its limit, writes the `--out` file, and then exits with an error. The limit is the smallest value of the 1-2-5 series that is at least 1.25 times the highest error of the families at that level. The cases that are exact for each mesh get `1e-6`. When a solver or a case change moves an error, run the case again and set the limit with the same rule.

## Regenerate the report

1. Run `pnpm validation` on a computer with no other heavy load. The solve times go into the report.
2. Make sure that the run passes and that the rates in the output are as expected.
3. Run `pnpm build`. The report page `validation_report.html` imports `validation/results.json` at build time.
4. Commit `validation/results.json`.

## Files

| Path                       | Content                                                              |
| -------------------------- | -------------------------------------------------------------------- |
| `validation/src/main.rs`   | Case runner and its options                                          |
| `validation/src/meshes.rs` | Hand-built meshes, the 4 cell patterns, the mesh from the app mesher |
| `validation/src/cases/`    | One file for each physics                                            |
| `validation/results.json`  | The committed results. Commit it again only when the solver changes. |
| `validation/report/`       | The Vue report page. It imports `results.json` at build time.        |
