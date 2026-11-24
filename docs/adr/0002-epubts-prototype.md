# ADR-0002: `@likecoin/epub-ts` for the Stage 0 prototype

- Status: accepted for Stage 0 only
- Date: 2026-11-24

## Context

Stage 0 evaluates local EPUB reading, navigation, common semantic formatting, and safe display of untrusted content. The owner approved trying `@likecoin/epub-ts`; this does not make it the permanent product dependency.

## Decision

Pin `@likecoin/epub-ts` 0.7.4. Pass the user-selected EPUB as an `ArrayBuffer`; use its default iframe rendition with `method: 'srcdoc'`, `allowScriptedContent: false`, `allowPopups: false`, and `replacements: 'base64'`. Provide chapter navigation and local previous/next controls.

## Consequences

- The package is BSD-2-Clause and declares JSZip as its one runtime dependency. Both are part of the prototype's third-party notice inventory.
- The publisher describes the package as Vite/browser compatible and supports modern browsers including Safari 13.4+. Actual macOS/Linux Tauri WebView compatibility remains untested.
- The library's section iframe uses `sandbox="allow-same-origin"`; scripts and popups must remain disabled. Its security guide warns that the library does not add its own CSP. The Tauri CSP therefore permits only local `blob:` and `data:` styles, local/data/blob images, and local/data fonts while blocking external origins and connect targets.
- Base64 resource replacement can increase memory for image-heavy EPUBs. Measure representative EPUBs before selecting a permanent resource strategy.
- EPUB ZIP limits and hostile archive behavior still need testing; the library dependency alone does not establish the application's import security requirements.

## References

- [epub.ts README](https://github.com/likecoin/epub.ts/blob/master/README.md)
- [epub.ts security model](https://github.com/likecoin/epub.ts/blob/master/SECURITY.md)
- [npm package metadata](https://www.npmjs.com/package/@likecoin/epub-ts)
