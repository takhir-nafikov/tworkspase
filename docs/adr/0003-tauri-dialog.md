# ADR-0003: Native project-folder selection with Tauri Dialog

- Status: accepted for Stage 1
- Decision date: 2026-11-26

## Context

Project creation and opening require selecting a directory through the operating system. A browser file input cannot reliably return a directory path for Rust-side project validation and creation.

## Decision

Use the official Tauri dialog plugin only for the native directory picker. Pin `@tauri-apps/plugin-dialog` 2.7.3 (MIT OR Apache-2.0) and `tauri-plugin-dialog` 2.7.3 (Apache-2.0 OR MIT) to align major/minor versions required by the Tauri CLI. Grant the application only `dialog:allow-open`; filesystem reads and writes remain in the typed Rust project service.

The plugin supports Windows, macOS, and Linux. The selected Rust crate requires Rust 1.77.2 or newer; the current workspace toolchain is newer.

## Consequences

- The user chooses the parent directory when creating a project and the project directory when opening one.
- The UI does not receive general filesystem permissions from the dialog plugin.
- Linux/macOS behavior still requires platform verification; this ADR does not claim it has been tested.

## References

- [Tauri Dialog plugin](https://v2.tauri.app/plugin/dialog/)
- [Plugin source and supported platforms](https://github.com/tauri-apps/plugins-workspace/tree/v2/plugins/dialog)
- [Crate metadata](https://crates.io/crates/tauri-plugin-dialog/2.7.3)
- [npm package metadata](https://www.npmjs.com/package/@tauri-apps/plugin-dialog/v/2.7.3)
