<p align="center"><img src="public/favicon.svg" alt="FEAther logo" width="128"></p>

# FEAther

Finite element analysis in the browser, to test 3D printed parts.

FEAther is a web application that runs fully in the browser. The user interface uses Vue. The core logic uses Rust, compiled to WebAssembly.

Use it [here](https://sphamba.github.io/feather/).

<p align="center"><img src="https://github.com/user-attachments/assets/853e18ff-c566-47f8-b9aa-26f60bfd4a61" alt="FEAther results step: von Mises stress on a bracket, with the weak points and their safety factors" width="100%"></p>

## Features

- Load an .stl part
- Select print orientation, material, walls and infill
- Generate mesh and run simulation in the browser
- Supports plasticity, large deformations, and contact
- Identify weak points and failure modes

## Notice

The validation cases compare the solver with analytical and reference values. See the [validation report](https://sphamba.github.io/feather/validation_report) and [docs/development/validation.md](docs/development/validation.md).

The results are estimates. They are not certified. If a failure of the part can hurt a person or cause damage, test the part and use safety margins before you use it.

## Use

Open [the app](https://sphamba.github.io/feather/) in a modern browser. Nothing needs to be installed. Everything runs locally in your browser.

## Develop

Install these tools: Node.js 24, pnpm, rustup and wasm-pack.

```sh
pnpm install
pnpm dev
```

Open the URL that the terminal shows (for example, `http://localhost:5173/feather/`). The server is also available on your local network.

For more data, refer to [docs/README.md](docs/README.md).

To contribute, refer to [CONTRIBUTING.md](CONTRIBUTING.md).
