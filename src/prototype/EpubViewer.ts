import type { Book, NavItem, Rendition } from '@likecoin/epub-ts';
import type { Translate } from '../i18n';

export class EpubViewer {
  readonly element = document.createElement('section');
  private book?: Book;
  private rendition?: Rendition;
  private loadSequence = 0;
  private disposed = false;
  private readonly fileInput = document.createElement('input');
  private readonly tocSelect = document.createElement('select');
  private readonly status = document.createElement('p');
  private readonly readerHost = document.createElement('div');
  private readonly previousButton = document.createElement('button');
  private readonly nextButton = document.createElement('button');

  constructor(private readonly t: Translate) {
    this.element.className = 'epub-viewer';
    this.fileInput.type = 'file';
    this.fileInput.accept = '.epub,application/epub+zip';
    this.fileInput.setAttribute('aria-label', t('loadEpub'));
    this.tocSelect.disabled = true;
    this.tocSelect.setAttribute('aria-label', t('epubToc'));
    this.status.className = 'epub-status';
    this.status.textContent = t('epubLocal');
    this.readerHost.className = 'epub-reader-host';

    const toolbar = document.createElement('div');
    toolbar.className = 'epub-toolbar';
    this.previousButton.textContent = '‹';
    this.previousButton.setAttribute('aria-label', t('previousPage'));
    this.previousButton.addEventListener('click', () => void this.turnPage(-1));
    this.nextButton.textContent = '›';
    this.nextButton.setAttribute('aria-label', t('nextPage'));
    this.nextButton.addEventListener('click', () => void this.turnPage(1));
    toolbar.append(this.fileInput, this.tocSelect, this.previousButton, this.nextButton);
    this.element.append(toolbar, this.status, this.readerHost);

    this.fileInput.addEventListener('change', this.onFileSelected);
    this.tocSelect.addEventListener('change', this.onTocSelected);
  }

  dispose() {
    this.disposed = true;
    this.loadSequence += 1;
    this.fileInput.removeEventListener('change', this.onFileSelected);
    this.tocSelect.removeEventListener('change', this.onTocSelected);
    this.clearBook();
  }

  updateLocale() {
    this.fileInput.setAttribute('aria-label', this.t('loadEpub'));
    this.tocSelect.setAttribute('aria-label', this.t('epubToc'));
    this.previousButton.setAttribute('aria-label', this.t('previousPage'));
    this.nextButton.setAttribute('aria-label', this.t('nextPage'));
    const placeholder = this.tocSelect.options[0];
    if (placeholder) placeholder.textContent = this.t('toc');
    this.status.textContent = this.book ? this.t('epubSecurity') : this.t('epubLocal');
  }

  private button(label: string, action: () => void, ariaLabel = label) {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = label;
    button.setAttribute('aria-label', ariaLabel);
    button.addEventListener('click', action);
    return button;
  }

  private clearBook() {
    this.rendition?.destroy();
    this.book?.destroy();
    this.rendition = undefined;
    this.book = undefined;
    this.readerHost.replaceChildren();
    this.tocSelect.replaceChildren();
    this.tocSelect.disabled = true;
  }

  private readonly onFileSelected = async () => {
    const file = this.fileInput.files?.[0];
    if (!file) return;
    await this.open(file);
  };

  async open(file: File) {
    const sequence = ++this.loadSequence;
    const startedAt = performance.now();
    this.clearBook();
    this.status.textContent = `${this.t('loading')} ${file.name}…`;

    try {
      const [{ default: ePub }, data] = await Promise.all([
        import('@likecoin/epub-ts'),
        file.arrayBuffer(),
      ]);
      if (this.disposed || sequence !== this.loadSequence) return;

      const book = ePub(data, { replacements: 'base64' });
      this.book = book;
      await book.opened;
      if (this.disposed || sequence !== this.loadSequence) {
        book.destroy();
        return;
      }

      const rendition = book.renderTo(this.readerHost, {
        width: '100%',
        height: '100%',
        flow: 'scrolled-doc',
        method: 'srcdoc',
        allowScriptedContent: false,
        allowPopups: false,
      });
      this.rendition = rendition;
      await rendition.display();
      if (this.disposed || sequence !== this.loadSequence) return;

      this.populateTableOfContents(book.navigation.toc);
      const title = book.packaging.metadata.title;
      this.status.textContent = `${title ? `${title} · ` : ''}${(performance.now() - startedAt).toFixed(1)} ms; ${this.t('epubSecurity')}`;
    } catch (error) {
      if (!this.disposed && sequence === this.loadSequence) {
        this.clearBook();
        this.status.textContent = `${this.t('epubOpenError')}: ${String(error)}`;
      }
    }
  }

  private populateTableOfContents(items: NavItem[]) {
    this.tocSelect.replaceChildren();
    const placeholder = document.createElement('option');
    placeholder.value = '';
    placeholder.textContent = this.t('toc');
    this.tocSelect.append(placeholder);

    const addItems = (entries: NavItem[], depth: number) => {
      for (const item of entries) {
        const option = document.createElement('option');
        option.value = item.href;
        option.textContent = `${'　'.repeat(depth)}${item.label}`;
        this.tocSelect.append(option);
        if (item.subitems?.length) addItems(item.subitems, depth + 1);
      }
    };
    addItems(items, 0);
    this.tocSelect.disabled = items.length === 0;
  }

  private readonly onTocSelected = () => {
    const href = this.tocSelect.value;
    if (!href || !this.rendition) return;
    void this.rendition.display(href).catch((error: unknown) => {
      this.status.textContent = `${this.t('openSectionError')}: ${String(error)}`;
    });
  };

  private async turnPage(direction: -1 | 1) {
    if (!this.rendition) return;
    try {
      if (direction < 0) await this.rendition.prev();
      else await this.rendition.next();
    } catch (error) {
      this.status.textContent = `${this.t('turnPageError')}: ${String(error)}`;
    }
  }
}
