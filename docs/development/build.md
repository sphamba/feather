# Build

## Scripts

The scripts are in `package.json`.

| Command             | Function                                                                                                          |
| ------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `pnpm wasm`         | Build the single-thread package `crates/core/pkg` with the `gpu` feature                                          |
| `pnpm wasm:threads` | Build the threaded package `crates/core/pkg-threads` with the features `threads,gpu` (`scripts/build-threads.sh`) |
| `pnpm dev`          | Build the two packages, then start the development server                                                         |
| `pnpm build`        | Build the two packages, do the type check, then build to `dist/`                                                  |
| `pnpm preview`      | Serve `dist/`                                                                                                     |

The two packages and the reasons for them are in [platform](../architecture/platform.md#webassembly-packages). `scripts/build-threads.sh` adds the `FEATURES` variable to the feature `threads`, for example `FEATURES=gpu`. Refer to [gpu](../architecture/gpu.md#build).

## Features

The Cargo features of `crates/core`:

| Feature       | Default | Function                                                                                                                     |
| ------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `simd-kernel` | on      | Hand-written `f64x2` code of the element kernels. Refer to [SIMD](#simd)                                                     |
| `simd-spmv`   | on      | Hand-written `f64x2` code of the BSR matrix-vector product. Refer to [SIMD](#simd)                                           |
| `threads`     | off     | Rayon thread pool (`wasm-bindgen-rayon` in the browser). `pkg-threads` and the native multi-thread tests use it              |
| `gpu`         | off     | wgpu device, GPU element tangents and GPU linear solves. The two app packages use it. Refer to [gpu](../architecture/gpu.md) |

The native checks use the same features:

```sh
cargo clippy --all-targets --features threads,gpu -- -D warnings
cargo clippy -p feather-core --target wasm32-unknown-unknown --lib --features gpu -- -D warnings
cargo test --release -p feather-core --features threads,gpu
```

## Sizes

Size of `feather_core_bg.wasm` after `wasm-opt`:

| Package       | With `gpu` | Without `gpu` |
| ------------- | ---------- | ------------- |
| `pkg`         | 2.73 MB    | 2.09 MB       |
| `pkg-threads` | 3.42 MB    | 2.82 MB       |

## SIMD

The two packages use the Wasm `simd128` target feature. `.cargo/config.toml` sets it for `pkg`. `scripts/build-threads.sh` sets it in `RUSTFLAGS` for `pkg-threads`, because `RUSTFLAGS` replaces the flags of the configuration file. With this flag, the compiler makes vector code from simple loops. A browser without Wasm SIMD cannot load the packages.

Hand-written `f64x2` code is behind Cargo features of `crates/core`. The two features are on by default.

| Feature       | Code                                                                                 | Results                  |
| ------------- | ------------------------------------------------------------------------------------ | ------------------------ |
| `simd-kernel` | `B^T C B` product of the element stiffness and of the nonlinear tangent (`add_btcb`) | Identical to scalar code |
| `simd-spmv`   | Row product of the BSR 3×3 matrix-vector product                                     | Rounding differences     |

A feature changes the code only on `wasm32` with `simd128`. On other targets, the scalar code runs. The lane code (`crates/core/src/util/simd.rs`) has a scalar pair version for other targets, so the native tests compare the lane code with the scalar code.

To build without the hand-written code, use `--no-default-features`:

```sh
wasm-pack build crates/core --target web --no-pack -- --no-default-features
```

`add_btcb` calculates `B^T (C B)`. When `C` is symmetric, it calculates only the upper triangle of the result and adds it to the two triangles. The tangent of the multiplicative plasticity is not symmetric, so this tangent uses the full product.

## Wasm optimization

`crates/core/Cargo.toml` gives the `wasm-opt` flags of the release build (`[package.metadata.wasm-pack.profile.release]`). By default, `wasm-opt -O` inlines each function that has one caller, at all sizes. Then the element kernels go into the async solve function. The solve function runs one time, and V8 does not replace a running Wasm function with optimized code. Thus the kernels stay in the baseline tier. In the scalar build, the nonlinear assembly is then 1.6 times slower, and with the lane code up to 1.1 times slower. `--one-caller-inline-max-function-size 1000` prevents this inlining of large functions.

## Outputs

`vite build` makes three pages: `index.html` (the app), `validation_report.html` (refer to [validation](validation.md)) and `fea_format_specification.html` (refer to [platform](../architecture/platform.md#specification-page)). It also writes `dist/sw.js` with the list of the build files. The base path is `/feather/` (`vite.config.ts`).

To test the service worker, use `pnpm build` and `pnpm preview`. `pnpm dev` does not register it.

## Deployment

On a tag `vX.Y.Z` on `main`, `.github/workflows/publish.yml` deploys `dist/` to GitHub Pages after all the checks pass. Refer to [tests](tests.md#continuous-integration). In the GitHub repository settings:

1. Set **Pages > Build and deployment > Source** to **GitHub Actions**.
2. In **Environments > github-pages > Deployment branches and tags**, add the tag rule `v*.*.*`. Without this rule, GitHub stops the deployment of a tag.
