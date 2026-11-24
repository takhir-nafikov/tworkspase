<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import { createDockview, themeLight, type IContentRenderer, type GroupPanelPartInitParameters } from 'dockview';
  import { EditorView, basicSetup } from 'codemirror';
  import { markdown } from '@codemirror/lang-markdown';
  import { PdfViewer } from './prototype/PdfViewer';
  import { EpubViewer } from './prototype/EpubViewer';

  let dockHost: HTMLDivElement;
  let ipcMessage = 'IPC ещё не проверен';
  let ipcBusy = false;
  let taskRunning = false;
  let taskMessage = 'Отменяемая фоновая задача не запускалась';
  let dockviewApi: ReturnType<typeof createDockview> | undefined;
  let panelSequence = 2;

  const sampleMarkdown = `# Прототип рабочего пространства

Это редактируемая Markdown-панель на CodeMirror 6.

## Проверки этапа 0

- Сохранить состояние двух панелей
- Проверить IPC между Svelte и Rust
- Открывать TXT, Markdown, PDF, EPUB и FB2 в универсальных вкладках
`;

  class DocumentPanel implements IContentRenderer {
    readonly element = document.createElement('div');
    private editor?: EditorView;
    private pdfViewer?: PdfViewer;
    private epubViewer?: EpubViewer;
    private documentApi?: GroupPanelPartInitParameters['api'];
    private documentInput?: HTMLInputElement;
    private documentBody?: HTMLDivElement;

    init(parameters: GroupPanelPartInitParameters) {
      const mode = String(parameters.params?.mode ?? 'read');
      this.documentApi = parameters.api;
      this.element.className = `document-panel ${mode === 'edit' ? 'document-panel--edit' : ''}`;

      if (mode === 'edit') {
        const toolbar = document.createElement('div');
        toolbar.className = 'editor-prototype-toolbar';
        const measureButton = document.createElement('button');
        const measureResult = document.createElement('span');
        measureButton.type = 'button';
        measureButton.textContent = 'Загрузить Markdown 1 МБ';
        measureButton.addEventListener('click', () => {
          const targetBytes = 1024 * 1024;
          const paragraph = 'Пример большого Markdown-документа: проверка набора текста, выделения и прокрутки.\n\n';
          const paragraphBytes = new TextEncoder().encode(paragraph).byteLength;
          const content = paragraph.repeat(Math.floor(targetBytes / paragraphBytes)) + 'x'.repeat(targetBytes % paragraphBytes);
          const startedAt = performance.now();
          this.editor?.dispatch({ changes: { from: 0, to: this.editor.state.doc.length, insert: content } });
          const dispatchMs = performance.now() - startedAt;
          requestAnimationFrame(() => requestAnimationFrame(() => {
            measureResult.textContent = `1 024 КиБ · dispatch ${dispatchMs.toFixed(1)} мс · кадр ${(performance.now() - startedAt).toFixed(1)} мс`;
          }));
        });
        toolbar.append(measureButton, measureResult);
        const editorHost = document.createElement('div');
        editorHost.className = 'editor-host';
        this.editor = new EditorView({
          doc: sampleMarkdown,
          extensions: [basicSetup, markdown()],
          parent: editorHost,
        });
        this.element.append(toolbar, editorHost);
        return;
      }
      this.createDocumentPicker();
    }

    dispose() {
      this.documentInput?.removeEventListener('change', this.onDocumentSelected);
      this.editor?.destroy();
      this.pdfViewer?.dispose();
      this.epubViewer?.dispose();
      this.editor?.destroy();
      this.editor = undefined;
    }

    private createDocumentPicker() {
      this.element.classList.add('document-panel--universal');
      const toolbar = document.createElement('div');
      toolbar.className = 'document-open-toolbar';
      const input = document.createElement('input');
      input.type = 'file';
      input.accept = '.txt,.md,.markdown,.pdf,.epub,.fb2,text/plain,text/markdown,application/pdf,application/epub+zip,application/x-fictionbook+xml';
      input.setAttribute('aria-label', 'Открыть документ любого поддерживаемого формата');
      this.documentInput = input;
      input.addEventListener('change', this.onDocumentSelected);
      toolbar.append(input);
      const body = document.createElement('div');
      body.className = 'document-open-body';
      body.textContent = 'Выберите TXT, Markdown, PDF, EPUB или FB2.';
      this.documentBody = body;
      this.element.append(toolbar, body);
    }

    private readonly onDocumentSelected = async () => {
      const file = this.documentInput?.files?.[0];
      const body = this.documentBody;
      if (!file || !body) return;
      const extension = file.name.split('.').pop()?.toLowerCase();
      this.pdfViewer?.dispose();
      this.epubViewer?.dispose();
      this.pdfViewer = undefined;
      this.epubViewer = undefined;
      body.replaceChildren();
      this.documentApi?.setTitle(file.name);

      if (extension === 'pdf') {
        this.pdfViewer = new PdfViewer();
        body.append(this.pdfViewer.element);
        await this.pdfViewer.open(file);
      } else if (extension === 'epub') {
        this.epubViewer = new EpubViewer();
        body.append(this.epubViewer.element);
        await this.epubViewer.open(file);
      } else if (extension === 'txt' || extension === 'md' || extension === 'markdown') {
        const text = await file.text();
        if (extension === 'txt') {
          const pre = document.createElement('pre');
          pre.className = 'plain-text-document';
          pre.textContent = text;
          body.append(pre);
        } else {
          this.editor = new EditorView({ doc: text, extensions: [basicSetup, markdown()], parent: body });
        }
      } else if (extension === 'fb2') {
        try {
          const xml = new DOMParser().parseFromString(await file.text(), 'application/xml');
          if (xml.querySelector('parsererror')) throw new Error('Некорректный XML');
          const bookBody = xml.getElementsByTagNameNS('*', 'body')[0];
          if (!bookBody) throw new Error('Не найдена основная часть книги');
          const book = document.createElement('article');
          book.className = 'fb2-book';
          const renderNode = (node: Node, parent: HTMLElement) => {
            if (node.nodeType === Node.TEXT_NODE) {
              parent.append(document.createTextNode(node.textContent ?? ''));
              return;
            }
            if (!(node instanceof Element)) return;
            const tags: Record<string, string> = {
              section: 'section', title: 'h2', subtitle: 'h3', p: 'p',
              emphasis: 'em', strong: 'strong', sub: 'sub', sup: 'sup',
              strikethrough: 'del', epigraph: 'blockquote', cite: 'blockquote',
              poem: 'div', stanza: 'div', v: 'p', 'text-author': 'cite',
            };
            const localName = node.localName.toLowerCase();
            if (localName === 'image' || localName === 'binary') return;
            const child = document.createElement(tags[localName] ?? 'span');
            if (localName === 'empty-line') child.className = 'fb2-empty-line';
            for (const nested of Array.from(node.childNodes)) renderNode(nested, child);
            parent.append(child);
          };
          for (const child of Array.from(bookBody.childNodes)) renderNode(child, book);
          body.append(book);
        } catch (error) {
          body.textContent = `Не удалось открыть FB2: ${String(error)}`;
        }
      } else {
        body.textContent = `Формат .${extension ?? 'неизвестен'} не поддерживается.`;
      }
    };
  }

  function initializeDockview() {
    const api = createDockview(dockHost, {
      theme: themeLight,
      createComponent: () => new DocumentPanel(),
    });
    const savedLayout = localStorage.getItem('tworkspace-stage0-dock-layout');
    if (savedLayout) {
      try {
        api.fromJSON(JSON.parse(savedLayout));
      } catch {
        localStorage.removeItem('tworkspace-stage0-dock-layout');
      }
    }
    if (api.panels.length === 0) {
      api.addPanel({ id: 'original', title: 'Открыть документ', component: 'document', params: { mode: 'read' } });
      api.addPanel({ id: 'translation', title: 'Перевод.md', component: 'document', params: { mode: 'edit' }, position: { referencePanel: 'original', direction: 'right' } });
    }
    api.onDidLayoutChange(() => localStorage.setItem('tworkspace-stage0-dock-layout', JSON.stringify(api.toJSON())));
    return api;
  }

  function addDocumentPanel() {
    if (!dockviewApi) return;
    const referencePanel = dockviewApi.activePanel?.id ?? 'original';
    const id = `prototype-panel-${++panelSequence}`;
    dockviewApi.addPanel({
      id,
      title: `Документ ${panelSequence - 1}`,
      component: 'document',
      params: { mode: 'read' },
      position: { referencePanel, direction: 'right' },
    });
  }

  async function checkIpc() {
    ipcBusy = true;
    try {
      ipcMessage = await invoke<string>('prototype_ping', { message: 'Связь UI ↔ Rust работает' });
    } catch (error) {
      ipcMessage = `IPC недоступен в браузерном режиме: ${String(error)}`;
    } finally {
      ipcBusy = false;
    }
  }

  async function startPrototypeTask() {
    taskRunning = true;
    taskMessage = 'Запускаем фоновую задачу…';
    try {
      await invoke('start_prototype_task', { taskId: 'prototype-demo' });
    } catch (error) {
      taskRunning = false;
      taskMessage = `Не удалось запустить задачу: ${String(error)}`;
    }
  }

  async function cancelPrototypeTask() {
    try {
      await invoke('cancel_prototype_task', { taskId: 'prototype-demo' });
      taskMessage = 'Отмена запрошена…';
    } catch (error) {
      taskMessage = `Не удалось отменить задачу: ${String(error)}`;
    }
  }

  onMount(() => {
    const dockview = initializeDockview();
    dockviewApi = dockview;
    let disposed = false;
    let unlisten: UnlistenFn | undefined;
    void listen<string>('prototype-task', ({ payload }) => {
      const [taskId, status, progress] = payload.split('|');
      if (taskId !== 'prototype-demo') return;
      if (status === 'progress') taskMessage = `Фоновая задача: шаг ${progress} из 20`;
      else {
        taskRunning = false;
        taskMessage = status === 'cancelled' ? 'Задача отменена без блокировки интерфейса' : 'Задача завершена';
      }
    }).then((stopListening) => {
      if (disposed) stopListening();
      else unlisten = stopListening;
    }).catch(() => {
      taskMessage = 'Фоновая задача доступна только в оболочке Tauri';
    });
    return () => {
      disposed = true;
      unlisten?.();
      dockview.dispose();
      dockviewApi = undefined;
    };
  });
</script>

<svelte:head>
  <title>T Workspace — технический прототип</title>
</svelte:head>

<div class="app-shell">
  <header class="topbar">
    <div class="brand-mark" aria-hidden="true">T</div>
    <div class="brand-copy">
      <strong>T Workspace</strong>
      <span>Технический прототип · этап 0</span>
    </div>
    <nav aria-label="Основное меню">
      <button class="menu-item menu-item--active">Проект</button>
      <button class="menu-item" disabled>Правка</button>
      <button class="menu-item" disabled>Вид</button>
    </nav>
    <div class="window-indicator">Tauri 2 · Svelte</div>
  </header>

  <main class="workspace">
    <aside class="project-rail" aria-label="Проект">
      <div class="rail-heading"><span>ПРОЕКТ</span><button aria-label="Свернуть панель">‹</button></div>
      <div class="tree-group"><span class="tree-caret">⌄</span><span>originals</span></div>
      <button class="tree-file tree-file--selected"><span class="file-icon file-icon--book">▤</span>chapter01.epub</button>
      <button class="tree-file"><span class="file-icon file-icon--book">▤</span>chapter02.pdf</button>
      <div class="tree-group"><span class="tree-caret">⌄</span><span>translations</span></div>
      <button class="tree-file"><span class="file-icon file-icon--markdown">M</span>chapter01.md</button>
      <div class="tree-group tree-group--muted"><span class="tree-caret">›</span><span>exports</span></div>
      <div class="rail-footer"><span class="status-dot"></span> Локальный прототип</div>
    </aside>

    <section class="work-area" aria-label="Документные панели">
      <div class="work-toolbar">
        <div><span class="toolbar-caption">РАБОЧЕЕ ПРОСТРАНСТВО</span><span class="toolbar-separator">/</span><span>2 панели</span></div>
        <button class="toolbar-action" onclick={checkIpc} disabled={ipcBusy}>
          {ipcBusy ? 'Проверка…' : 'Проверить IPC'}
        </button>
        <button class="toolbar-action" onclick={startPrototypeTask} disabled={taskRunning}>Запустить фоновую задачу</button>
        <button class="toolbar-action" onclick={cancelPrototypeTask} disabled={!taskRunning}>Отменить</button>
        <button class="toolbar-action" onclick={addDocumentPanel}>Новая вкладка документа</button>
      </div>
      <div class="dock-host" bind:this={dockHost}></div>
      <footer class="statusbar">
        <span class="saved-indicator"><span class="status-dot"></span> Состояние не сохраняется в файл</span>
        <span class="ipc-status" aria-live="polite">{ipcMessage} · {taskMessage}</span>
        <span>Этап 0</span>
      </footer>
    </section>
  </main>
</div>
