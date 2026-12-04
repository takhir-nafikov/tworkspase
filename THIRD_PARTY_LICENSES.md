# Third-party licenses (Stage 3 additions)

This is a targeted notice for the Stage 3 export additions, not a complete audit of every direct/transitive package or the final distributable.

| Component | Version | License | Use |
| --- | --- | --- | --- |
| `pdf-lib` | 1.17.1 | MIT | PDF generation |
| `@pdf-lib/fontkit` | 1.1.1 | MIT | Embedding Unicode fonts in PDF |
| `jszip` | 3.10.2 | MIT or GPL-3.0-or-later; MIT selected | EPUB package generation; already used transitively by `@likecoin/epub-ts` |
| Noto Sans Regular | pinned by SHA-256 `B85C38ECEA8A7CFB39C24E395A4007474FA5A4FC864F6EE33309EB4948D232D5` | SIL Open Font License 1.1 | Embedded font for Cyrillic and Unicode PDF text; license at `public/fonts/OFL.txt`; source: [Noto Fonts repository](https://github.com/notofonts/noto-fonts/blob/main/hinted/ttf/NotoSans/NotoSans-Regular.ttf) |

`pdf-lib`'s installed dependencies include `@pdf-lib/standard-fonts` 1.0.0 (MIT), `@pdf-lib/upng` 1.0.1 (MIT), and `pako` 1.0.11 (MIT and Zlib). `@pdf-lib/fontkit` uses `pako` 1.0.11. JSZip's installed dependencies include `lie` 3.3.0 (MIT), `pako` 1.0.11 (MIT and Zlib), `readable-stream` 2.3.8 (MIT), and `setimmediate` 1.0.5 (MIT). Versions are locked in `package-lock.json`.

The npm audit for the current install reported zero known vulnerabilities. This does not constitute a license or artifact audit. Before distribution, regenerate notices from the full locked dependency graph and inspect the packaged application.

## Stage 4 additions

| Component | Version | License | Use |
| --- | --- | --- | --- |
| `rusqlite` | 0.43.0 | MIT | Rust SQLite API; default features disabled, only `bundled` enabled |
| `libsqlite3-sys` | 0.40.0 | MIT | Native SQLite binding used by `rusqlite` |
| SQLite amalgamation | bundled by `libsqlite3-sys` | Public domain | SQLite engine compiled into the Rust application |
| `csv` | 1.4.0 | MIT or Unlicense | CSV import/export |
| `csv-core` | 0.1.13 | MIT or Unlicense | CSV parser dependency |
| `rust-stemmers` | 1.2.0 | MIT and BSD-3-Clause | Snowball stemming for English and Russian |
| `@codemirror/state` | 6.7.6 | MIT | State effects for dictionary highlight refresh |
| `@codemirror/view` | 6.43.15 | MIT | Viewport-aware CodeMirror decorations |

Versions are pinned in `Cargo.lock` and `package-lock.json`. `rusqlite` uses `default-features = false` and `bundled`; SQLCipher, OpenSSL, rusqlite cache and SQLite WASM features are not enabled. This section records the direct and relevant bundled components for Stage 4 only; it is not a complete audit of the dependency graph or final installer.

## Stage 5 additions

| Component | Version | License | Use |
| --- | --- | --- | --- |
| `reqwest` | 0.13.5 | MIT OR Apache-2.0 | Official Google Translate and DeepL HTTP APIs; default features disabled, `json`, `rustls`, and `system-proxy` enabled; redirects disabled in provider clients |
| `sha2` | 0.11.3 | MIT OR Apache-2.0 | SHA-256 for document revisions and translation-cache keys |
| `tokio` | 1.54.1 | MIT | Already pulled by Tauri/Reqwest and used by Tauri's runtime; no direct Tokio dependency added |
| `rustls` | 0.23.46 | Apache-2.0 OR ISC OR MIT | TLS implementation selected by Reqwest's `rustls` feature |
| `aws-lc-sys` / AWS-LC | 0.47.0 / 1.19.0 | ISC, Apache-2.0, MIT, BSD-3-Clause, MIT-0 alternatives | Cryptographic backend selected by Reqwest's Rustls feature; package metadata lists component licenses |

Versions are pinned in `Cargo.lock`. `reqwest` 0.13.5 declares Rust 1.85; `sha2` 0.11.2 declares Rust 1.88. Current CI uses Rust stable. The Windows dependency graph also contains Tauri-related `cssparser`/`selectors` packages under MPL-2.0; `cargo metadata` reports additional platform/optional packages. This is a dependency-graph finding, not a complete packaged-artifact audit. Distribution still needs a complete license and notice review, including MPL source/notice obligations and all target-specific packages.

CI runs `npm run check:licenses`. It walks Cargo's resolved workspace dependency graph and checks installed npm package metadata against the permissive-license allowlist. The exact current MPL-2.0 Tauri versions above are recorded exceptions with warnings; new MPL versions, unknown licenses, and missing license metadata fail the check. Optional npm packages for other operating systems that are not installed on the runner and the final installers still require platform-specific review.

Official API references checked for this stage: [Google Translate v2](https://docs.cloud.google.com/translate/docs/reference/rest/v2/translate), [Google Cloud Translation pricing](https://cloud.google.com/products/translate/pricing), [DeepL Translate API](https://developers.deepl.com/api-reference/translate/request-translation), [DeepL authentication](https://developers.deepl.com/docs/getting-started/auth), and [DeepL API plans](https://support.deepl.com/hc/en-us/articles/360021200939-DeepL-API-plans). These services require provider credentials; price and quota conditions can change, and no cost-free access is promised.

## Stage 6 additions

| Component | Version | License | Use |
| --- | --- | --- | --- |
| `keyring` | 4.2.0 | MIT OR Apache-2.0 | System credential store abstraction; default `v1` features |
| `keyring-core` | 1.1.0 | MIT OR Apache-2.0 | Core keyring API used by `keyring` |
| `windows-native-keyring-store` | 1.1.0 | MIT OR Apache-2.0 | Windows Credential Manager store |
| `apple-native-keyring-store` | 1.0.3 | MIT OR Apache-2.0 | macOS Keychain store (target-specific) |
| `zbus-secret-service-keyring-store` | 1.0.1 | MIT OR Apache-2.0 | Linux Secret Service store (target-specific) |

Versions are pinned in `Cargo.lock`. `keyring` 4.2.0 and its platform stores declare Rust 1.85–1.88; CI uses Rust stable. The Windows graph also resolves Linux-only `zbus`/`secret-service` packages because keyring's default `v1` feature includes all three platform stores; they are not built into the Windows binary. `npm run check:licenses` reported 567 reachable Cargo packages and 92 installed npm packages, with the existing MPL-2.0 Tauri baseline warnings. This section is a targeted notice, not a complete audit of the final installers for all target OSes.

AI requests use the existing `reqwest`/`rustls` stack. No new HTTP client dependency was added for Stage 6. AI provider text and keys are not written to logs or project settings; key storage behavior is covered in ADR-0005 and the Stage 6 report.

## Stage 7 additions

| Component | Version | License | Use |
| --- | --- | --- | --- |
| `similar` | 3.2.1 | Apache-2.0 | Line-oriented diff for AI proofreading |
| `bstr` | 1.14.0 | MIT OR Apache-2.0 | Transitive dependency of `similar` |

Versions are pinned in `Cargo.lock`. The diff is built in Rust and returned to the frontend as UTF-16 offsets; the frontend applies only selected changes through a CodeMirror transaction. Diff and undo behavior are described in ADR-0006 and the Stage 7 report. This remains a targeted notice, not a complete audit of the final artifact.

## Stage 8 additions

| Component | Version | License | Use |
| --- | --- | --- | --- |
| `uuid` | 1.29.3 | Apache-2.0 OR MIT | Stable UUIDs for documents, versions and links |

`uuid` declares Rust 1.89; CI uses Rust stable. Versions are pinned in `Cargo.lock`. History and links are stored in the project-local `.workspace/history.sqlite`; the schema and limitations are described in ADR-0007 and the Stage 8 report. This remains a targeted notice, not a complete audit of the final artifact.

## Stage 9 additions

| Component | Version | License | Use |
| --- | --- | --- | --- |
| `vitest` | 5.1.2 | MIT | Frontend unit tests |
| `@playwright/test` | 1.65.2 | Apache-2.0 | Frontend E2E tests |
| Playwright Chromium | downloaded by Playwright | Chromium/BSD-style notices | Test runtime only; not part of the application bundle |

Versions are pinned in `package-lock.json`. Playwright browsers are downloaded by the test environment and are not redistributed with T Workspace. `npm run check:licenses` reported 569 reachable Cargo packages and 112 installed npm packages; `npm audit --omit=dev` reported zero vulnerabilities. The Windows MSI/NSIS artifacts were built locally but not signed or audited as a complete distribution.
