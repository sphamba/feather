# Contributing

## Branches

Open pull requests against `dev`. `main` has the releases.

## Setup

| Tool       | Source                                                                                                           |
| ---------- | ---------------------------------------------------------------------------------------------------------------- |
| Node, pnpm | Node.js 24. The pnpm version is in `package.json` (`packageManager`)                                             |
| Rust       | rustup. `rust-toolchain.toml` sets the pinned toolchain, the `wasm32-unknown-unknown` target, clippy and rustfmt |
| Nightly    | `scripts/build-threads.sh` installs its pinned nightly toolchain for the threaded package                        |
| wasm-pack  | Builds the WebAssembly packages                                                                                  |

```sh
pnpm install
pnpm dev
```

The first full build (`pnpm build`) takes approximately 2 min on a computer with 16 threads. The download of the crates and of the nightly toolchain adds time. Refer to [setup](docs/development/setup.md) and [build](docs/development/build.md).

## Hooks and commits

`pnpm install` installs the Git hooks with lefthook (`lefthook.yml`). If your pnpm configuration ignores scripts, run `pnpm lefthook install`.

| Hook         | Checks                                                                        |
| ------------ | ----------------------------------------------------------------------------- |
| `pre-commit` | oxlint, oxfmt, `pnpm typecheck`, `cargo fmt --all --check` and `cargo clippy` |
| `commit-msg` | commitlint                                                                    |

Commit messages must agree with [Conventional Commits](https://www.conventionalcommits.org/), for example `fix(core): stop the solve when the mesh is empty`. The maximum length of the header is 100 characters.

## Documentation

Write the documentation in [ASD-STE100 Simplified Technical English](https://www.asd-ste100.org/). Use tables for comparisons. The index is in [docs/README.md](docs/README.md). The design records are in [docs/design/](docs/design/).

## Checks before a pull request

CI (`.github/workflows/tests.yml`) runs these commands. Run them before you open a pull request:

```sh
pnpm lint
pnpm format:check
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo clippy -p feather-core --all-targets -- -D warnings
cargo test -p feather-core
cargo test -p feather-validation
cargo test -p feather-core --features threads -- thread
cargo run --release -p feather-validation -- --quick
pnpm build
pnpm test
```

The Playwright smoke tests are local only: run `pnpm exec playwright install chromium` once, then `pnpm e2e`.

Refer to [tests](docs/development/tests.md) and [benchmarks](docs/development/benchmarks.md).

## Validation

Refer to [validation](docs/development/validation.md).

| Change                             | Run                                                                                |
| ---------------------------------- | ---------------------------------------------------------------------------------- |
| A change that can move the results | Quick run: `cargo run --release -p feather-validation -- --quick`, less than 1 min |
| A solver change                    | Full run: `pnpm validation`, approximately 1 hour. Then regenerate the report      |

To regenerate the report:

1. Run `pnpm validation` on a computer with no other heavy load. The solve times go into the report.
2. Make sure that the run passes and that the rates in the output are as expected.
3. Run `pnpm build`. The report page `validation_report.html` imports `validation/results.json` at build time.
4. Commit `validation/results.json`.

When a change moves an error above its limit, set the limit again with the rule in [error limits](docs/development/validation.md#error-limits).

## Releases

A release is a semver tag `vX.Y.Z` on `main`. The maintainer creates each release on GitHub, so that GitHub writes the release notes:

1. Go to **Releases > Draft a new release**.
2. Type the new tag `vX.Y.Z` and select the target `main`.
3. Click **Generate release notes**, then **Publish release**.

The new tag starts `.github/workflows/publish.yml`. It runs the tests, then deploys the app to GitHub Pages. The first tag is `v1.0.0`.

After a change of the solver version (`crates/core/Cargo.toml`), make the example study again. In the app, open **Try an example**, go to **Solve**, click **Regenerate mesh** and **Run simulation**, then **Refine simulation** one time. Click **Export FEAther study** and replace `assets/simple_bracket.fea` with the file. A test in `src/components/steps/PartStep.spec.ts` fails until you do this.
