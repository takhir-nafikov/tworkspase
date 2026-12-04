# Dependency audit exceptions

`cargo audit` runs in CI. The following RustSec advisories are explicitly
ignored in `.cargo/audit.toml` because the current Tauri/keyring stack has no
compatible fixed version. Re-check them when upgrading dependencies.

| Advisory | Crate | Why ignored | Revisit |
| --- | --- | --- | --- |
| RUSTSEC-2026-0543 | `chrono` | Optional `serde_with` dependency present in `Cargo.lock`, not in the resolved graph. | When `serde_with`/Tauri drops it or when chrono is replaced. |
| RUSTSEC-2024-0370 | `proc-macro-error` | Transitive through `glib-macros`/`gtk3-macros` on Linux. No fixed release. | When Tauri GTK3 dependencies move off it. |
| RUSTSEC-2026-0371 | `zbus_names` | Transitive through keyring's Linux Secret Service store (`zbus` 5). | When keyring/store updates to a maintained zbus. |
| RUSTSEC-2026-0370 | `zvariant` | Same keyring/zbus path. | Same. |
| RUSTSEC-2026-0372 | `zvariant_derive` | Same keyring/zbus path. | Same. |
| RUSTSEC-2024-0429 | `glib` | Tauri's GTK3 stack uses glib 0.18; the fix is glib >= 0.20. | When Tauri moves to the newer GTK stack. |

These are not vulnerabilities in T Workspace code. The Linux warnings affect
only the target-specific dependency graph; Windows builds do not compile them.
`npm audit --omit=dev` is separate and currently reports zero vulnerabilities.

Do not remove an exception without checking the actual dependency graph and
running `cargo audit` again.