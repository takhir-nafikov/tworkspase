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
