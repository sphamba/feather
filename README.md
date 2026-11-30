<p align="center"><img src="public/favicon.svg" alt="FEAther logo" width="128"></p>

# FEAther

Finite element analysis in the browser, to test 3D printed parts.

FEAther is a web application that runs fully in the browser. The user interface uses Vue. The core logic uses Rust, compiled to WebAssembly.

Try the [live demo](https://sphamba.github.io/feather/).

## Features

- Load an STL part.
- Select the print orientation, the material, the walls and the infill.
- Add supports and loads.
- Make the mesh with wall prisms.
- Solve the analysis.
- Show the stress, the displacement and the safety factor.

## Use

Open the live demo in a modern browser. You do not need to install software.

## Develop

Install these tools: Node.js 24, pnpm, rustup and wasm-pack.

```sh
pnpm install
pnpm dev
```

Open the URL that the terminal shows (for example, `http://localhost:5173/feather/`). The server is also available on your local network.

For more data, refer to [docs/development.md](docs/development.md).
