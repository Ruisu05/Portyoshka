# Rust/Tauri port notes

This branch (`rust-rebuild`) re-implements Portyoshka's backend in Rust using
Tauri 2 while keeping the React renderer. See
[`docs/rust-port-plan.md`](rust-port-plan.md) for the architecture, module
interfaces and per-stream ownership.

Quick start:

```sh
npm install
npm run dev      # tauri dev (Vite + Rust)
npm run build    # tauri build (installers)
cargo check      # from src-tauri/
```

The Electron implementation lives on the `main` branch.
