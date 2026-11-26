import { cp, mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const projectRoot = fileURLToPath(new URL('../', import.meta.url));
const outputDirectory = process.argv[2] === 'dist' ? 'dist' : 'public';
const pdfAssetDirectory = path.join(projectRoot, outputDirectory, 'pdfjs');
await mkdir(pdfAssetDirectory, { recursive: true });

for (const assetDirectory of ['cmaps', 'standard_fonts']) {
  await cp(
    path.join(projectRoot, 'node_modules', 'pdfjs-dist', assetDirectory),
    path.join(pdfAssetDirectory, assetDirectory),
    { recursive: true, force: true },
  );
}

if (outputDirectory === 'dist') {
  await cp(
    path.join(projectRoot, 'public', 'fonts'),
    path.join(projectRoot, 'dist', 'fonts'),
    { recursive: true, force: true },
  );
}
