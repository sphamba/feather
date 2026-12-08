# Build

## Scripts

The scripts are in `package.json`.

| Command             | Function                                                                          |
| ------------------- | --------------------------------------------------------------------------------- |
| `pnpm wasm`         | Build the single-thread package `crates/core/pkg`                                 |
| `pnpm wasm:threads` | Build the threaded package `crates/core/pkg-threads` (`scripts/build-threads.sh`) |
| `pnpm dev`          | Build the two packages, then start the development server                         |
| `pnpm build`        | Build the two packages, do the type check, then build to `dist/`                  |
| `pnpm preview`      | Serve `dist/`                                                                     |

The two packages and the reasons for them are in [platform](../architecture/platform.md#webassembly-packages). `scripts/build-threads.sh` gives the `FEATURES` variable to Cargo, for example `FEATURES=gpu`. Refer to [gpu](../architecture/gpu.md#build).

## SIMD

The two packages use the Wasm `simd128` target feature. `.cargo/config.toml` sets it for `pkg`. `scripts/build-threads.sh` sets it in `RUSTFLAGS` for `pkg-threads`, because `RUSTFLAGS` replaces the flags of the configuration file. With this flag, the compiler makes vector code from simple loops. A browser without Wasm SIMD cannot load the packages.

Hand-written `f64x2` code is behind Cargo features of `crates/core`. Each feature is off by default.

| Feature       | Code                                                                                    | Results                  |
| ------------- | --------------------------------------------------------------------------------------- | ------------------------ |
| `simd-kernel` | `B^T C B` product of the element stiffness and of the nonlinear tangent (`add_btcb`)    | Identical to scalar code |
| `simd-spmv`   | Row product of the BSR 3×3 matrix-vector product                                        | Rounding differences     |
| `simd-vec`    | Dot product and the two dot products of the PCG step (all dots of the solvers use them) | Rounding differences     |

A feature changes the code only on `wasm32` with `simd128`. On other targets, the scalar code runs. The lane code (`crates/core/src/simd.rs`) has a scalar pair version for other targets, so the native tests compare the lane code with the scalar code.

To build with features:

```sh
wasm-pack build crates/core --target web --no-pack -- --features simd-kernel,simd-vec
FEATURES=simd-kernel,simd-vec pnpm wasm:threads
```

## Outputs

`vite build` makes three pages: `index.html` (the app), `validation_report.html` (refer to [validation](validation.md)) and `fea_format_specification.html` (refer to [platform](../architecture/platform.md#specification-page)). It also writes `dist/sw.js` with the list of the build files. The base path is `/feather/` (`vite.config.ts`).

To test the service worker, use `pnpm build` and `pnpm preview`. `pnpm dev` does not register it.

## Deployment

On a push to `main`, `.github/workflows/ci.yml` deploys `dist/` to GitHub Pages after all the checks pass. Refer to [tests](tests.md#continuous-integration). In the GitHub repository settings, set **Pages > Build and deployment > Source** to **GitHub Actions**.
