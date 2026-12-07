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

The two packages and the reasons for them are in [platform](../architecture/platform.md#webassembly-packages).

## Outputs

`vite build` makes three pages: `index.html` (the app), `validation_report.html` (refer to [validation](validation.md)) and `fea_format_specification.html` (refer to [platform](../architecture/platform.md#specification-page)). It also writes `dist/sw.js` with the list of the build files. The base path is `/feather/` (`vite.config.ts`).

To test the service worker, use `pnpm build` and `pnpm preview`. `pnpm dev` does not register it.

## Deployment

On a push to `main`, `.github/workflows/ci.yml` deploys `dist/` to GitHub Pages after all the checks pass. Refer to [tests](tests.md#continuous-integration). In the GitHub repository settings, set **Pages > Build and deployment > Source** to **GitHub Actions**.
