# Setup

## Tools

| Tool       | Source                                                                                                                          |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Node, pnpm | `package.json` (`packageManager`)                                                                                               |
| Rust       | `rust-toolchain.toml` sets the pinned toolchain, the `wasm32-unknown-unknown` target, clippy and rustfmt. rustup installs them. |
| Nightly    | `scripts/build-threads.sh` installs its pinned nightly toolchain for the threaded package.                                      |
| wasm-pack  | Builds the WebAssembly packages.                                                                                                |

## First run

```sh
pnpm install
pnpm dev
```

`pnpm dev` builds the two WebAssembly packages, then starts the Vite server on the local network. If you change the Rust code while the server runs, run `pnpm wasm` (and `pnpm wasm:threads` for the threaded package) again.

## Repository layout

| Path                 | Content                                                            |
| -------------------- | ------------------------------------------------------------------ |
| `src/`               | Vue app (TypeScript). Refer to [app](../architecture/app.md).      |
| `crates/core/`       | Rust core, compiled to WebAssembly                                 |
| `crates/core/pkg*/`  | Generated WebAssembly packages (not in Git)                        |
| `validation/`        | Validation cases and report. Refer to [validation](validation.md). |
| `scripts/`           | Build scripts                                                      |
| `docs/`              | Documentation. Refer to [docs](../README.md).                      |
| `.github/workflows/` | CI and deployment                                                  |

## Git hooks

`pnpm install` installs the hooks with lefthook (`lefthook.yml`). If your pnpm configuration ignores scripts, run `pnpm lefthook install`. The pre-commit hook does the lint, format, type check, `cargo fmt` and `cargo clippy` on the staged files.

## Commit messages

Commit messages must agree with [Conventional Commits](https://www.conventionalcommits.org/). commitlint checks each message.
