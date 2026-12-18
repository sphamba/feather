# Platform

FEAther is a static Progressive Web App. GitHub Pages serves it, and all computation runs in the browser.

## Worker

The core runs in a Web Worker (`src/engine/core.worker.ts`), so the page stays responsive during a long mesh or solve. `src/engine/core.ts` sends the requests and receives the progress messages. Each project store has its own worker, which starts at the first request.

Stop:

- A nonlinear solve (Large rotations, Large strain or Plasticity) gets a shared stop flag. The core checks it during the solve and returns the last converged load step, with a note that gives the load fraction.
- All other requests stop when the app terminates the worker. The next request starts a new worker and loads the part again from the bytes in the store, then the last finished mesh.

Panic: the panic hook of the core (`start` in `crates/core/src/api/mod.rs`) throws the panic message as a JS string. The worker returns it with `restart`, and `src/engine/core.ts` terminates that worker and rejects its requests with the message. A WebAssembly trap (for example `unreachable`) gets the same result. The next request starts a new worker as above, so the app stays usable without a reload. A panic on a rayon thread of the threaded package does not get to the worker, because the worker waits for the pool on a lock. Thus the hook sends the message on a `BroadcastChannel`. `src/engine/core.ts` gives a name to this channel for each worker, and the worker sends the name to the core with `setPanicChannel`. When a message comes on the channel, `src/engine/core.ts` terminates the worker and rejects its requests with the message.

## WebAssembly packages

The Rust crate `crates/core` compiles to two packages with `wasm-bindgen`:

| Package       | Build                                                            | Use                                                |
| ------------- | ---------------------------------------------------------------- | -------------------------------------------------- |
| `pkg`         | `pnpm wasm` (pinned Rust)                                        | One thread. All browsers.                          |
| `pkg-threads` | `pnpm wasm:threads` (`scripts/build-threads.sh`, pinned nightly) | rayon with `wasm-bindgen-rayon` and shared memory. |

`loadCore` in `src/engine/parallel.ts` selects the package. The threaded package needs a cross-origin isolated page and a shared memory. A shared memory must declare a maximum, and no fixed value is safe on all devices. Thus `loadCore` tries a large maximum, then a smaller one, then falls back to `pkg`. The phone values are smaller. Refer to [0015](../design/0015-parallel.md).

## Cores

The default thread count is the logical core count minus one (`defaultCores`). **Detect** in the Solve step measures the speed for each thread count (`detectCores`, `searchCores` in `src/engine/cores.ts`) and keeps the best count in the local storage key `feather-cores`. The measured numbers are in [benchmarks](../development/benchmarks.md).

## Service worker

`src/sw.js` is the service worker. The `serviceWorker()` plugin in `vite.config.ts` adds the hashed list of the build files to it. On install it keeps these files in a cache, so the app works offline after the first visit.

GitHub Pages cannot set the COOP and COEP headers. The service worker adds them to each response, also from the cache. Thus the page is cross-origin isolated and can use the threaded package. The first visit reloads the page once, so that the service worker controls it. After a new deployment, the app asks the user to reload. `pnpm dev` does not register the service worker.

## Specification page

The `specification()` plugin in `vite.config.ts` builds `fea_format_specification.html` from [the .fea specification](../reference/fea-format/README.md) with `scripts/markdown.ts`. The converter supports only the Markdown that the specification uses, with no dependency. The SVG figures stay next to the Markdown, so GitHub shows them too.

## Limits

- The wasm32 memory limit is 4 GiB. A very fine mesh can fail with an out-of-memory error.
- Without cross-origin isolation (for example, the first visit before the reload), the app uses one thread.
