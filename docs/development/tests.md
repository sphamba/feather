# Tests

## Commands

| Command                                            | Tests                                                                 |
| -------------------------------------------------- | --------------------------------------------------------------------- |
| `pnpm test`                                        | The Vitest tests (`*.spec.ts`). Build the WebAssembly packages first. |
| `pnpm typecheck`, `pnpm lint`, `pnpm format:check` | vue-tsc, oxlint and oxfmt                                             |
| `cargo test`                                       | All the Rust tests, with `threads` (`feather-validation` enables it)  |
| `cargo test -p feather-core`                       | All the tests of `feather-core`, without `threads`                    |
| `cargo test --release -- --ignored`                | The benchmarks and the long tests (`#[ignore]`)                       |
| `pnpm validation`                                  | The validation cases. Refer to [validation](validation.md).           |

The test profile in `Cargo.toml` compiles the Rust tests with optimization. The debug assertions stay on.

## Continuous integration

`.github/workflows/ci.yml` runs on each pull request and on each push to `main`. It does the lint, the format checks, clippy, the tests and the build. It runs all the tests of `feather-core` and `feather-validation`. With the `threads` feature, it runs only the tests that have `thread` in their name.

## Rules

- A test that reads a doc uses its path in `docs/`. `src/study.spec.ts` reads the published schema and validator in `docs/reference/fea-format/`.
- Thread-count tests check that a result does not depend on the thread count.
- The benchmark numbers are in [benchmarks](benchmarks.md).
