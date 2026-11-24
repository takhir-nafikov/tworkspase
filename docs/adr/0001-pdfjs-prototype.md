# ADR-0001: PDF.js for the Stage 0 prototype

- Status: accepted for Stage 0 only
- Date: 2026-11-24

## Context

Stage 0 must evaluate PDF rendering with the original page layout, selectable text, and search over a PDF text layer. PDF.js is a candidate named in `SPECIFICATION.md`. The prototype runs in the Tauri WebView and must not load document resources from the network.

## Decision

Use `pdfjs-dist` 6.5.438 for the Stage 0 PDF experiment. Bundle its worker, CMaps, and standard fonts locally. Disable WASM with `useWasm: false` and use PDF.js JavaScript fallbacks so the CSP does not need to permit WebAssembly compilation. Load PDFs only after the user selects a file. This decision is limited to the prototype and does not select the product's permanent PDF architecture.

## Consequences

- The published package metadata identifies PDF.js as Apache-2.0; its worker and supporting assets are part of the redistributed prototype and require inclusion in the final third-party notice inventory.
- Current Node 24.11 satisfies the package's published engine range (`>=22.13.0 || >=24`).
- The worker and supporting assets increase the frontend output. Vite currently reports the worker at about 2.25 MB and warns about JavaScript chunks above 500 KB.
- Loading locally bundled CMaps, fonts, and decoders requires same-origin `connect-src`; the Tauri CSP now allows `'self'` while keeping the existing IPC endpoints and allowing no remote origins.
- JavaScript fallback may be slower or less capable for some image decoders; this remains to be evaluated with representative PDFs.
- Search works only on a PDF text layer. Scanned pages have no OCR and must be presented as unsearchable.
- Browser/WebView rendering, selection, worker/font loading, and security behavior still require manual checks in the Tauri window and on other target operating systems. PDF.js documents its modern build for current browsers, while Tauri uses the system WebView; minimum WebKit compatibility is not yet confirmed.

## References

- [PDF.js repository and documentation](https://github.com/mozilla/pdf.js)
- [pdfjs-dist package metadata](https://www.npmjs.com/package/pdfjs-dist)
