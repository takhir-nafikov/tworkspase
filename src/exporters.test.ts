import { describe, expect, it } from 'vitest';
import { buildExport } from './exporters';

const chapters = [
  { title: 'First', content: '# Heading\n\n**Bold** and `code`.' },
  { title: 'Second', content: '- one\n- two' },
];

function text(bytes: Uint8Array) {
  return new TextDecoder().decode(bytes);
}

describe('buildExport', () => {
  it('builds Markdown with the requested chapter order', async () => {
    const output = text(await buildExport('Book', chapters, 'md'));
    expect(output).toContain('# Book');
    expect(output).toContain('## First');
    expect(output).toContain('## Second');
    expect(output.indexOf('## First')).toBeLessThan(output.indexOf('## Second'));
  });

  it('converts Markdown to plain text for TXT export', async () => {
    const output = text(await buildExport('Book', chapters, 'txt'));
    expect(output).toContain('Book');
    expect(output).toContain('Heading');
    expect(output).toContain('Bold and code.');
    expect(output).toContain('• one');
    expect(output).not.toContain('**Bold**');
  });
});