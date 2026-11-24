import type { PDFDocumentLoadingTask, PDFDocumentProxy, PDFPageProxy, RenderTask, TextLayer } from 'pdfjs-dist';

type PdfJs = typeof import('pdfjs-dist');

export class PdfViewer {
  readonly element = document.createElement('section');
  private loadingTask?: PDFDocumentLoadingTask;
  private pdf?: PDFDocumentProxy;
  private renderTask?: RenderTask;
  private textLayer?: TextLayer;
  private pageNumber = 1;
  private readonly status = document.createElement('p');
  private readonly pageHost = document.createElement('div');
  private readonly searchInput = document.createElement('input');
  private readonly loadButton = document.createElement('input');
  private disposed = false;
  private pdfjs?: PdfJs;

  constructor() {
    this.element.className = 'pdf-viewer';
    this.loadButton.type = 'file';
    this.loadButton.accept = '.pdf,application/pdf';
    this.loadButton.setAttribute('aria-label', 'Выбрать PDF-файл');
    this.searchInput.type = 'search';
    this.searchInput.placeholder = 'Поиск по текстовому слою';
    this.searchInput.setAttribute('aria-label', 'Поиск в PDF');

    const toolbar = document.createElement('div');
    toolbar.className = 'pdf-toolbar';
    toolbar.append(this.loadButton, this.searchInput, this.button('Найти', () => void this.search()));
    toolbar.append(this.button('‹', () => void this.changePage(-1), 'Предыдущая страница'));
    toolbar.append(this.button('›', () => void this.changePage(1), 'Следующая страница'));
    this.status.className = 'pdf-status';
    this.status.textContent = 'Выберите PDF. Обработка файла остаётся локальной.';
    this.pageHost.className = 'pdf-page-host';
    this.element.append(toolbar, this.status, this.pageHost);

    this.loadButton.addEventListener('change', this.onFileSelected);
  }

  dispose() {
    this.disposed = true;
    this.renderTask?.cancel();
    this.textLayer?.cancel();
    void this.loadingTask?.destroy();
    this.loadButton.removeEventListener('change', this.onFileSelected);
  }

  private button(label: string, action: () => void, ariaLabel = label) {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = label;
    button.setAttribute('aria-label', ariaLabel);
    button.addEventListener('click', action);
    return button;
  }

  private readonly onFileSelected = async () => {
    const file = this.loadButton.files?.[0];
    if (!file) return;
    await this.open(file);
  };

  async open(file: File) {
    const startedAt = performance.now();

    this.renderTask?.cancel();
    this.textLayer?.cancel();
    await this.loadingTask?.destroy();
    this.pdf = undefined;
    this.pageHost.replaceChildren();
    this.status.textContent = `Открываем ${file.name}…`;

    try {
      this.pdfjs ??= await import('pdfjs-dist');
      if (this.disposed) return;
      this.pdfjs.GlobalWorkerOptions.workerSrc = (await import('pdfjs-dist/build/pdf.worker.mjs?url')).default;
      const assetBaseUrl = new URL('pdfjs/', window.location.href).href;
      this.loadingTask = this.pdfjs.getDocument({
        data: await file.arrayBuffer(),
        cMapUrl: `${assetBaseUrl}cmaps/`,
        cMapPacked: true,
        standardFontDataUrl: `${assetBaseUrl}standard_fonts/`,
        useWasm: false,
      });
      this.pdf = await this.loadingTask.promise;
      this.pageNumber = 1;
      await this.renderPage();
      if (!this.disposed) {
        this.status.textContent = `Страница 1 из ${this.pdf?.numPages ?? 0} · первая страница и текстовый слой ${(performance.now() - startedAt).toFixed(1)} мс`;
      }
    } catch (error) {
      if (!this.disposed) this.status.textContent = `Не удалось открыть PDF: ${String(error)}`;
    }
  }

  private async changePage(delta: number) {
    if (!this.pdf) return;
    const next = this.pageNumber + delta;
    if (next < 1 || next > this.pdf.numPages) return;
    this.pageNumber = next;
    await this.renderPage();
  }

  private async renderPage() {
    if (!this.pdf || !this.pdfjs) return;
    const page = await this.pdf.getPage(this.pageNumber);
    if (this.disposed) return;
    await this.render(page);
  }

  private async render(page: PDFPageProxy) {
    const scale = Math.min(1.4, Math.max(0.6, (this.pageHost.clientWidth - 32) / page.getViewport({ scale: 1 }).width));
    const viewport = page.getViewport({ scale });
    const wrapper = document.createElement('div');
    wrapper.className = 'pdf-page';
    wrapper.style.width = `${viewport.width}px`;
    wrapper.style.height = `${viewport.height}px`;
    const canvas = document.createElement('canvas');
    canvas.width = Math.ceil(viewport.width);
    canvas.height = Math.ceil(viewport.height);
    canvas.style.width = `${viewport.width}px`;
    canvas.style.height = `${viewport.height}px`;
    const textContainer = document.createElement('div');
    textContainer.className = 'textLayer';
    textContainer.style.setProperty('--scale-factor', String(scale));
    wrapper.append(canvas, textContainer);
    this.pageHost.replaceChildren(wrapper);
    this.status.textContent = `Страница ${this.pageNumber} из ${this.pdf?.numPages ?? 0} · выделение текста доступно`;

    const context = canvas.getContext('2d');
    if (!context) throw new Error('Canvas 2D недоступен');
    this.renderTask = page.render({ canvas, canvasContext: context, viewport });
    await this.renderTask.promise;
    if (this.disposed) return;

    const textContent = await page.getTextContent();
    this.textLayer = new this.pdfjs!.TextLayer({ textContentSource: textContent, container: textContainer, viewport });
    await this.textLayer.render();
  }

  private async search() {
    const needle = this.searchInput.value.trim().toLocaleLowerCase();
    if (!needle || !this.pdf) return;
    this.status.textContent = 'Ищем по текстовому слою…';
    for (let pageNo = 1; pageNo <= this.pdf.numPages; pageNo += 1) {
      const page = await this.pdf.getPage(pageNo);
      const content = await page.getTextContent();
      const text = content.items.map((item) => 'str' in item ? item.str : '').join(' ').toLocaleLowerCase();
      if (text.includes(needle)) {
        this.pageNumber = pageNo;
        await this.render(page);
        this.status.textContent = `Найдено на странице ${pageNo} из ${this.pdf.numPages}. Выделите текст мышью для проверки.`;
        return;
      }
    }
    this.status.textContent = 'Совпадений нет. Поиск работает только по имеющемуся текстовому слою; OCR не выполняется.';
  }
}
