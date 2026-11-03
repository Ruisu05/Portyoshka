# Rust/Tauri port notes

Portyoshka's backend is implemented in Rust using Tauri 2, while the renderer
stays React/TypeScript. See [`docs/rust-port-plan.md`](rust-port-plan.md) for
the architecture, module interfaces and per-stream ownership.

Quick start:

```sh
npm install
npm run dev      # tauri dev (Vite + Rust)
npm run build    # tauri build (installers)
cargo check      # from src-tauri/
```

The previous Electron/TypeScript implementation remains in git history up to
release 1.3.8 (`ac0b4d2`).
