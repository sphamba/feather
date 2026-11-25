# Feather

Feather is a web application that runs fully in the browser. The user interface uses Vue. The core logic uses Rust, compiled to WebAssembly.

**Live demo:** <https://sphamba.github.io/feather/>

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
