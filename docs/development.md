# Development

## Layout

| Path                 | Content                                    |
| -------------------- | ------------------------------------------ |
| `src/`               | Vue application (TypeScript)               |
| `src/stores/`        | Pinia stores                               |
| `src/components/`    | Vue components (timeline, 3D view, steps)  |
| `src/assets/fonts/`  | Self-hosted font (SIL Open Font License)   |
| `crates/core/`       | Rust crate, compiled to WebAssembly        |
| `crates/core/pkg/`   | Generated WebAssembly package (not in Git) |
| `.github/workflows/` | CI and deployment                          |

The application imports the WebAssembly package with the `@wasm` alias. The Web Worker `src/core.worker.ts` loads the module. Each project store has its own worker, which starts at the first request. `src/core.ts` sends the requests to the worker.

## Toolchain

`rust-toolchain.toml` sets the Rust version, the `wasm32-unknown-unknown` target, clippy and rustfmt. rustup installs them automatically.

## Scripts

| Command             | Function                                                                              |
| ------------------- | ------------------------------------------------------------------------------------- |
| `pnpm dev`          | Build the WebAssembly package (debug), then start the development server on `0.0.0.0` |
| `pnpm build`        | Build the WebAssembly package (release), do the type check, then build to `dist/`     |
| `pnpm preview`      | Serve `dist/`                                                                         |
| `pnpm wasm`         | Build the WebAssembly package only                                                    |
| `pnpm test`         | Run the unit tests (Vitest). Build the WebAssembly package first                      |
| `pnpm typecheck`    | Do the type check (vue-tsc)                                                           |
| `pnpm lint`         | Lint the code (oxlint)                                                                |
| `pnpm format`       | Format the code (oxfmt)                                                               |
| `pnpm format:check` | Check the format                                                                      |

Rust commands: `cargo fmt`, `cargo clippy`, `cargo test`.

If you change the Rust code while `pnpm dev` runs, run `pnpm wasm --dev` again.

## Git hooks

`pnpm install` installs the hooks with lefthook (`lefthook.yml`). If your pnpm configuration ignores scripts, run `pnpm lefthook install`.

Before each commit, the hooks do these checks on the staged files:

- Lint (oxlint)
- Format (oxfmt)
- Type check (vue-tsc)
- Rust format (`cargo fmt --check`)
- Rust lint (`cargo clippy -D warnings`)

## Commit messages

Commit messages must agree with [Conventional Commits](https://www.conventionalcommits.org/). commitlint checks each message. Examples:

```text
feat: add mesh import
fix(core): correct normal direction
docs: update development guide
```

## Continuous integration

`ci.yml` runs on each pull request and on each push to `main`. It does the lint, format, type check, Rust checks, tests and build.

The test profile in `Cargo.toml` compiles the Rust tests with optimization (`opt-level = 3`). The debug assertions stay on. CI runs all the tests of `feather-core` without the `threads` feature. With the `threads` feature, it runs only the tests that have `thread` in their name.

### Full local test set

| Command                             | Tests                                                                 |
| ----------------------------------- | --------------------------------------------------------------------- |
| `cargo test`                        | All the Rust tests, with `threads` (`feather-validation` enables it)  |
| `cargo test -p feather-core`        | All the tests of `feather-core`, without `threads`                    |
| `cargo test --release -- --ignored` | The benchmarks and the long tests (`#[ignore]`). CI does not run them |
| `pnpm build`, then `pnpm test`      | The Vitest tests, with the release WebAssembly packages               |

## Deployment

`pages.yml` runs on each push to `main`. It builds the application and deploys `dist/` to GitHub Pages. The base path is `/feather/` (refer to `vite.config.ts`).

### Service worker and offline use

FEAther is a Progressive Web App. You can install it from the browser, and it operates offline after the first visit.

- `src/sw.js` is the service worker. `vite build` adds the list of files to it and writes it to `dist/sw.js`. The list has the application, the font, the two WebAssembly packages, their workers, the icons and `public/manifest.webmanifest`. The list does not have the example files in `assets/`.
- On install, the service worker keeps all the files of the list in a cache. It sends the files from this cache, and it gets all other files from the network.
- The service worker adds the COOP and COEP headers to each response, also to the responses from the cache. Thus the page stays cross-origin isolated offline and can use all the cores.
- The first visit reloads the page once, so that the service worker controls it.
- After a new deployment, the browser installs the new service worker. The app then asks the user to reload. When the user accepts, the new service worker starts and the page reloads. If the user does not accept, the new version starts when all the tabs of the app close.
- When the browser is offline, the app does not show "Try an example".
- `pnpm dev` does not register the service worker. To test it, use `pnpm build` and `pnpm preview`.

In the GitHub repository settings, set **Pages > Build and deployment > Source** to **GitHub Actions**.

### Studies in the browser

The app keeps many studies in IndexedDB, so that a page reload does not lose them.

- `src/storage.ts` has the IndexedDB calls. The database is `feather`, version 2. The object store `studies` has one record for each study: the id, the name, the date of the last change, the thumbnail and the summary for the row of the start page. The object store `files` has the bytes of the study file for each id (refer to [study-format.md](study-format.md)). The list does not read the bytes.
- The local storage key `feather-open-study` has the id of the open study. On page load, the loading screen stays until the app opens this study. The open uses the same code as **Open FEAther study**. When the app shows the start page (the brand or **Back to studies**), it removes the key, so that a reload shows the start page. When the app shows the study again, it writes the key again. If the list does not have a study with this id, the app shows the start page.
- Version 1 had one record with the key `current` in `studies`. On the first start, the app opens this record as a new study and saves it. The same transaction deletes the old record. If the app cannot open the old record, the old record stays, and the app shows the start page with no error.
- An import of a new part, an example or a `.fea` file makes a new study. A click on a row of the start page opens that study. If the app cannot open a study, it shows an error and keeps the record.
- While a file or a study loads, the `loading` state of the project store is true. In the workbench, a drop on the 3D view or a file of the Part step makes the 3D view dim with a spinner until the new part shows or the import fails.
- The app saves the open study 1 s after the last change to the settings, the supports, the loads, the points, the solve switches or the convergence study. It saves at once after an import, an open, a mesh, a solve, a refine or a buckling check. A save writes to the open study only.
- An open of a study does not change its date.
- The app does not save while a mesh, a solve, a refine, a buckling check, a simplification or an import runs. It saves when the operation ends.
- At each save, the viewer gives a thumbnail of the part (WebP, 200 × 176 px). If the viewer is not visible, the study keeps its last thumbnail.
- If a save fails (for example, the browser has no more space), the app keeps the last saved bytes and shows an error with a **Download .fea** button. It shows this error one time until a save is correct again.
- The name in the record is the name of the study. **Rename** changes only the record. **Duplicate** copies the record and the bytes with a new id. **Delete** removes the record and the bytes. The delete of the open study closes it and shows the start page.
