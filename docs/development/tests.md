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
| `pnpm e2e`                                         | The Playwright smoke tests (`e2e/*.e2e.ts`) in Chromium. Local only.  |

Before the first `pnpm e2e`, run `pnpm exec playwright install chromium`. `pnpm e2e` builds the app and starts `vite preview`. CI does not run it.

The test profile in `Cargo.toml` compiles the Rust tests with optimization. The debug assertions stay on.

## Continuous integration

`.github/workflows/ci.yml` runs on each pull request, on each push to `main` and `dev`, and by hand (`workflow_dispatch`).

- The `check` job does the lint, the format checks, clippy, the tests and the build. It runs all the tests of `feather-core` and `feather-validation`. With the `threads` feature, it runs only the tests that have `thread` in their name. The time limit is 30 minutes.
- The `deploy` job runs only on `main`, and only after the `check` job passes. It deploys the `dist/` of the `check` job to GitHub Pages. Refer to [build](build.md#deployment).
- A new run cancels the older run of the same branch or pull request. On `main`, the older run continues.
- The Rust version is the version in `rust-toolchain.toml`. The threaded package uses the nightly version in `scripts/build-threads.sh`.

Maintainer setting: in the GitHub repository, set **Settings > Actions > General > Approval for running fork pull request workflows from contributors** to **Require approval for all external contributors**. Then CI does not run on a pull request from an external contributor before the maintainer approves the run.

## Rules

- A test that reads a doc uses its path in `docs/`. `src/study.spec.ts` reads the published schema and validator in `docs/reference/fea-format/`.
- Thread-count tests check that a result does not depend on the thread count.
- The benchmark numbers are in [benchmarks](benchmarks.md).
