# AmrolDrop Desktop

Offline, encrypted, peer-to-peer wireless file transfer host for Windows (Tauri 2 + Rust + Axum + React + TypeScript + Tailwind CSS).

## Quick Start

```powershell
npm install
npx tsc --noEmit
npm test
npm run tauri build
```

Run `cargo test` inside `src-tauri/` to execute the Rust unit and pinned-TLS HTTPS/WebSocket integration tests.
