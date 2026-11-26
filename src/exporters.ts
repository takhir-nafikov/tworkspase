import type { PDFDocument, PDFFont, PDFPage } from 'pdf-lib';

export type ExportFormat = 'md' | 'txt' | 'pdf' | 'epub';
export type ExportChapter = { title: string; content: string };

export async function buildExport(
  title: string,
  chapters: ExportChapter[],
  format: ExportFormat,
): Promise<Uint8Array> {
  if (format === 'md') return new TextEncoder().encode(markdownDocument(title, chapters));
  if (format === 'txt') return new TextEncoder().encode(plainDocument(title, chapters));
  if (format === 'pdf') return makePdf(title, chapters);
  return makeEpub(title, chapters);
}

function markdownDocument(title: string, chapters: ExportChapter[]) {
  return [`# ${title}`, ...chapters.flatMap((chapter) => [`## ${chapter.title}`, chapter.content])].join('\n\n---\n\n');
}

function plainDocument(title: string, chapters: ExportChapter[]) {
  return [title, ...chapters.flatMap((chapter) => [chapter.title, markdownToPlain(chapter.content)])].join('\n\n────────────────────\n\n');
}

function markdownToPlain(markdown: string) {
  return markdown.split(/\r?\n/).map((line) => {
    if (/^\s*(```|~~~)/.test(line)) return '';
    return line
      .replace(/^\s{0,3}#{1,6}\s+/, '')
      .replace(/^\s*>\s?/, '')
      .replace(/^\s*(?:[-+*]|\d+[.)])\s+/, '• ')
      .replace(/!?(\[([^\]]*)\])\(([^)]+)\)/g, (_match, _link, label: string, url: string) => label ? `${label} (${url})` : url)
      .replace(/`([^`]+)`/g, '$1')
      .replace(/\*\*([^*]+)\*\*/g, '$1')
      .replace(/__([^_]+)__/g, '$1')
      .replace(/\*([^*]+)\*/g, '$1')
      .replace(/_([^_]+)_/g, '$1');
  }).join('\n');
}

async function makePdf(title: string, chapters: ExportChapter[]) {
  const [{ PDFDocument, rgb }, fontkitModule] = await Promise.all([
    import('pdf-lib'),
    import('@pdf-lib/fontkit'),
  ]);
  const fontkit = fontkitModule.default;
  const fontResponse = await fetch(new URL('/fonts/NotoSans-Regular.ttf', window.location.href));
  if (!fontResponse.ok) throw new Error('export_font_unavailable');
  const fontBytes = await fontResponse.arrayBuffer();
  const pdf = await PDFDocument.create();
  pdf.registerFontkit(fontkit);
  const font = await pdf.embedFont(fontBytes, { subset: true });
  pdf.setTitle(title);
  pdf.setProducer('T Workspace');

  const pageSize: [number, number] = [595.28, 841.89];
  const margin = 48;
  const width = pageSize[0] - margin * 2;
  let page: PDFPage;
  let y = 0;
  const addPage = () => {
    page = pdf.addPage(pageSize);
    y = pageSize[1] - margin;
  };
  const drawLine = (value: string, size: number, gapAfter: number) => {
    const lines = wrapText(value, font, size, width);
    for (const line of lines) {
      if (y < margin + size * 1.4) addPage();
      page.drawText(line, { x: margin, y: y - size, size, font, color: rgb(0.12, 0.14, 0.18) });
      y -= size * 1.45;
    }
    y -= gapAfter;
  };
  addPage();
  drawLine(title, 22, 14);
  for (const [index, chapter] of chapters.entries()) {
    if (index > 0 && y < pageSize[1] - margin - 72) addPage();
    drawLine(chapter.title, 17, 8);
    for (const sourceLine of markdownToPlain(chapter.content).split('\n')) {
      drawLine(sourceLine, /^\s*•/.test(sourceLine) ? 10 : 11, sourceLine ? 3 : 5);
    }
  }
  return pdf.save();
}

function wrapText(value: string, font: PDFFont, size: number, maxWidth: number) {
  if (!value) return [''];
  const words = value.split(/\s+/u);
  const lines: string[] = [];
  let line = '';
  for (const word of words) {
    const candidate = line ? `${line} ${word}` : word;
    if (font.widthOfTextAtSize(candidate, size) <= maxWidth) {
      line = candidate;
      continue;
    }
    if (line) lines.push(line);
    line = '';
    for (const character of Array.from(word)) {
      if (line && font.widthOfTextAtSize(line + character, size) > maxWidth) {
        lines.push(line);
        line = character;
      } else {
        line += character;
      }
    }
  }
  if (line) lines.push(line);
  return lines;
}

async function makeEpub(title: string, chapters: ExportChapter[]) {
  const { default: JSZip } = await import('jszip');
  const zip = new JSZip();
  const chapterFiles = chapters.map((_chapter, index) => `chapter-${index + 1}.xhtml`);
  zip.file('mimetype', 'application/epub+zip', { compression: 'STORE', createFolders: false });
  zip.file('META-INF/container.xml', '<?xml version="1.0" encoding="UTF-8"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>');
  zip.file('OEBPS/styles/book.css', 'body{font-family:serif;line-height:1.55;margin:5%;}h1,h2,h3{line-height:1.2}pre{white-space:pre-wrap}');
  zip.file('OEBPS/nav.xhtml', `<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>${xml(title)}</title></head><body><nav epub:type="toc"><h1>${xml(title)}</h1><ol>${chapters.map((chapter, index) => `<li><a href="${chapterFiles[index]}">${xml(chapter.title)}</a></li>`).join('')}</ol></nav></body></html>`);
  chapters.forEach((chapter, index) => {
    zip.file(`OEBPS/${chapterFiles[index]}`, `<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>${xml(chapter.title)}</title><link rel="stylesheet" type="text/css" href="styles/book.css"/></head><body><h1>${xml(chapter.title)}</h1>${markdownToXhtml(chapter.content)}</body></html>`);
  });
  const manifest = [
    '<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>',
    '<item id="css" href="styles/book.css" media-type="text/css"/>',
    ...chapterFiles.map((file, index) => `<item id="chapter-${index + 1}" href="${file}" media-type="application/xhtml+xml"/>`),
  ].join('');
  const spine = chapterFiles.map((_file, index) => `<itemref idref="chapter-${index + 1}"/>`).join('');
  zip.file('OEBPS/content.opf', `<?xml version="1.0" encoding="UTF-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id" xml:lang="und"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="book-id">urn:uuid:${crypto.randomUUID()}</dc:identifier><dc:title>${xml(title)}</dc:title><dc:language>und</dc:language><meta property="dcterms:modified">${new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')}</meta></metadata><manifest>${manifest}</manifest><spine>${spine}</spine></package>`);
  return zip.generateAsync({ type: 'uint8array', compression: 'DEFLATE', compressionOptions: { level: 6 } });
}

function markdownToXhtml(source: string) {
  const lines = source.split(/\r?\n/);
  const output: string[] = [];
  let list: 'ul' | 'ol' | undefined;
  let inCode = false;
  let code: string[] = [];
  const closeList = () => {
    if (list) output.push(`</${list}>`);
    list = undefined;
  };
  for (const line of lines) {
    if (/^\s*(```|~~~)/.test(line)) {
      closeList();
      if (inCode) output.push(`<pre><code>${xml(code.join('\n'))}</code></pre>`);
      code = [];
      inCode = !inCode;
      continue;
    }
    if (inCode) { code.push(line); continue; }
    const heading = line.match(/^\s{0,3}(#{1,6})\s+(.+)$/);
    const item = line.match(/^\s*(?:([-+*])|(\d+)[.)])\s+(.+)$/);
    if (heading) { closeList(); output.push(`<h${heading[1].length}>${inlineXhtml(heading[2])}</h${heading[1].length}>`); }
    else if (item) {
      const nextList = item[2] ? 'ol' : 'ul';
      if (list !== nextList) { closeList(); list = nextList; output.push(`<${list}>`); }
      output.push(`<li>${inlineXhtml(item[3])}</li>`);
    } else if (/^\s*>/.test(line)) { closeList(); output.push(`<blockquote><p>${inlineXhtml(line.replace(/^\s*>\s?/, ''))}</p></blockquote>`); }
    else if (line.trim()) { closeList(); output.push(`<p>${inlineXhtml(line.trim())}</p>`); }
    else closeList();
  }
  closeList();
  if (inCode) output.push(`<pre><code>${xml(code.join('\n'))}</code></pre>`);
  return output.join('\n');
}

function inlineXhtml(value: string) {
  const tokenPattern = /(`[^`]+`|\*\*[^*]+\*\*|__[^_]+__|\*[^*]+\*|_[^_]+_|!?\[[^\]]*\]\([^)]+\))/g;
  return value.split(tokenPattern).map((part) => {
    if (!part) return '';
    if (part.startsWith('`') && part.endsWith('`')) return `<code>${xml(part.slice(1, -1))}</code>`;
    const link = part.match(/^!?\[([^\]]*)\]\(([^)]+)\)$/);
    if (link) {
      const safeHref = /^(https?:|mailto:)/i.test(link[2]) ? link[2] : '';
      return safeHref ? `<a href="${xml(safeHref)}">${xml(link[1] || safeHref)}</a>` : xml(link[1] || link[2]);
    }
    if ((part.startsWith('**') && part.endsWith('**')) || (part.startsWith('__') && part.endsWith('__'))) return `<strong>${xml(part.slice(2, -2))}</strong>`;
    if ((part.startsWith('*') && part.endsWith('*')) || (part.startsWith('_') && part.endsWith('_'))) return `<em>${xml(part.slice(1, -1))}</em>`;
    return xml(part);
  }).join('');
}

function xml(value: string) {
  return value.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/'/g, '&apos;');
}
