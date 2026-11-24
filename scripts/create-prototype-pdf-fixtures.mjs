import { mkdir, writeFile } from 'node:fs/promises';

const outputDirectory = new URL('../prototype-fixtures/', import.meta.url);
await mkdir(outputDirectory, { recursive: true });

function makePdf(content, withTextFont) {
  const resources = withTextFont ? '<< /Font << /F1 5 0 R >> >>' : '<< >>';
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources ${resources} /Contents 4 0 R >>`,
    `<< /Length ${Buffer.byteLength(content, 'ascii')} >>\nstream\n${content}\nendstream`,
  ];
  if (withTextFont) objects.push('<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman /Encoding /WinAnsiEncoding >>');

  let pdf = '%PDF-1.4\n% T Workspace generated fixture\n';
  const offsets = [0];
  for (let i = 0; i < objects.length; i += 1) {
    offsets.push(Buffer.byteLength(pdf, 'ascii'));
    pdf += `${i + 1} 0 obj\n${objects[i]}\nendobj\n`;
  }
  const xrefOffset = Buffer.byteLength(pdf, 'ascii');
  pdf += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (const offset of offsets.slice(1)) pdf += `${String(offset).padStart(10, '0')} 00000 n \n`;
  pdf += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xrefOffset}\n%%EOF\n`;
  return Buffer.from(pdf, 'ascii');
}

const textContent = 'BT /F1 18 Tf 72 720 Td (T Workspace PDF text-layer fixture) Tj 0 -32 Td (Search this sentence: sample paragraph for selection.) Tj ET';
const imageOnlyContent = '0.94 g 0 0 612 792 re f 0.15 g 72 720 390 28 re f 72 660 430 10 re f 72 630 400 10 re f 72 600 420 10 re f 72 570 350 10 re f';

await writeFile(new URL('with-text-layer.pdf', outputDirectory), makePdf(textContent, true));
await writeFile(new URL('without-text-layer.pdf', outputDirectory), makePdf(imageOnlyContent, false));
