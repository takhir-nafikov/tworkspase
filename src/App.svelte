<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { open as openNativeDialog } from '@tauri-apps/plugin-dialog';
  import { createDockview, themeDark, themeLight, type IContentRenderer, type GroupPanelPartInitParameters } from 'dockview';
  import { EditorView, basicSetup } from 'codemirror';
  import { markdown } from '@codemirror/lang-markdown';
  import { translate, type Locale, type MessageKey, type Translate } from './i18n';
  import { PdfViewer } from './prototype/PdfViewer';
  import { EpubViewer } from './prototype/EpubViewer';
  import { buildExport, type ExportFormat } from './exporters';

  let dockHost = $state<HTMLDivElement>();
  let locale = $state<Locale>('ru');
  let themeMode = $state<'system' | 'light' | 'dark'>('system');
  let projectSummary = $state<ProjectSummary | undefined>();
  let recentProjects = $state<string[]>([]);
  let projectName = $state('');
  let projectError = $state('');
  let projectBusy = $state(false);
  let exportDialogOpen = $state(false);
  let exportBusy = $state(false);
  let exportTitle = $state('');
  let exportFileName = $state('complete_book');
  let exportFormat = $state<ExportFormat>('md');
  let exportChapters = $state<Array<{ relative_path: string; name: string; selected: boolean }>>([]);
  let entries = $state<ProjectEntry[]>([]);
  let expandedFolders = $state<Record<string, boolean>>({ originals: true, translations: true, exports: true });
  let documentStatus = $state('');
  let dockviewApi: ReturnType<typeof createDockview> | undefined;
  let panelSequence = 2;
  let treeRefreshTimer: ReturnType<typeof setInterval> | undefined;
  let sessionSaveTimer: ReturnType<typeof setTimeout> | undefined;

  type ProjectSummary = { path: string; manifest: { schema_version: number; name: string } };
  type GlobalSettings = { schema_version: number; locale: Locale; theme: 'system' | 'light' | 'dark'; recent_projects: string[] };
  type ProjectEntry = { relative_path: string; name: string; directory: boolean };
  type RecoveryDraft = { relative_path: string; content: string; saved_unix_ms: number };
  type WorkspaceSession = { schema_version: number; layout: Record<string, unknown> | null };
  const t: Translate = (key: MessageKey) => translate(locale, key);

  function documentErrorText(error: unknown) {
    const code = String(error);
    if (code === 'external_change_conflict') return t('documentConflict');
    if (code === 'document_not_found') return t('documentUnavailable');
    if (code === 'document_already_exists') return t('documentAlreadyExists');
    if (code === 'import_destination_exists') return t('importDestinationExists');
    if (code === 'export_destination_exists') return t('exportDestinationExists');
    if (code === 'invalid_archive') return t('importInvalidArchive');
    if (code === 'archive_limit_exceeded') return t('importArchiveLimit');
    if (code === 'unsupported_format') return t('documentUnsupported');
    return t('documentError');
  }

  function projectErrorText(error: unknown) {
    const code = String(error);
    if (code === 'invalid_name') return t('projectInvalidName');
    if (code === 'already_exists') return t('projectAlreadyExists');
    if (code === 'not_project') return t('projectNotFound');
    if (code === 'invalid_manifest') return t('projectInvalidManifest');
    if (code.startsWith('unsupported_schema:')) return t('projectUnsupportedSchema');
    if (code === 'missing_project_directory') return t('projectMissingDirectory');
    if (code === 'invalid_settings') return t('projectInvalidSettings');
    return t('projectIoError');
  }

  class DocumentPanel implements IContentRenderer {
    readonly element = document.createElement('div');
    private editor?: EditorView;
    private pdfViewer?: PdfViewer;
    private epubViewer?: EpubViewer;
    private api?: GroupPanelPartInitParameters['api'];
    private path?: string;
    private baseline?: string;
    private editable = false;
    private dirty = false;
    private externalChange = false;
    private failedConflict = false;
    private statusNode?: HTMLSpanElement;
    private body?: HTMLDivElement;
    private modeButton?: HTMLButtonElement;
    private reloadButton?: HTMLButtonElement;
    private findButton?: HTMLButtonElement;
    private saveButton?: HTMLButtonElement;
    private searchButton?: HTMLButtonElement;
    private searchInput?: HTMLInputElement;
    private searchCount?: HTMLSpanElement;
    private searchControls?: HTMLDivElement;
    private formatButtons: HTMLButtonElement[] = [];
    private saveTimer?: ReturnType<typeof setTimeout>;
    private recoveryTimer?: ReturnType<typeof setTimeout>;
    private revisionTimer?: ReturnType<typeof setInterval>;
    private scrollSaveTimer?: ReturnType<typeof setTimeout>;
    private navigationSequence = 0;
    private saveInFlight?: Promise<void>;
    private recoveryInFlight: Promise<void> = Promise.resolve();
    private recoverySequence = 0;
    private lastRevision = 0;
    private disposed = false;
    private contentLoaded = false;
    private loadingPath?: string;
    private readonly readOnlyKeydown = (event: Event) => {
      if (this.editable || !(event instanceof KeyboardEvent)) return;
      const key = event.key.toLowerCase();
      const safeShortcut = (event.ctrlKey || event.metaKey) && ['a', 'c', 'f'].includes(key);
      const blocked = !safeShortcut && (key.length === 1 || ['backspace', 'delete', 'enter', 'tab'].includes(key)
        || (event.ctrlKey || event.metaKey));
      if (blocked) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    };
    private readonly readOnlyInput = (event: Event) => {
      if (!this.editable) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    };

    init(parameters: GroupPanelPartInitParameters) {
      this.api = parameters.api;
      this.element.className = 'document-panel document-panel--universal';
      const toolbar = document.createElement('div');
      toolbar.className = 'document-toolbar';
      this.modeButton = document.createElement('button');
      this.modeButton.type = 'button';
      this.modeButton.addEventListener('click', this.toggleMode);
      this.modeButton.disabled = true;
      for (const [label, prefix, suffix, block, key] of [
        ['B', '**', '**', false, 'formatBold'],
        ['I', '*', '*', false, 'formatItalic'],
        ['H', '## ', '', true, 'formatHeading'],
        ['•', '- ', '', true, 'formatList'],
        ['❞', '> ', '', true, 'formatQuote'],
        ['<>', '`', '`', false, 'formatCode'],
        ['🔗', '[', '](url)', false, 'formatLink'],
      ] as const) {
        const button = document.createElement('button');
        button.type = 'button';
        button.textContent = label;
        button.dataset.labelKey = key;
        button.setAttribute('aria-label', t(key));
        button.addEventListener('click', () => this.applyFormatting(prefix, suffix, block));
        this.formatButtons.push(button);
      }
      const findButton = document.createElement('button');
      findButton.type = 'button';
      findButton.textContent = t('findInDocument');
      this.findButton = findButton;
      findButton.title = t('findInDocument');
      findButton.addEventListener('click', this.openSearch);
      this.searchButton = findButton;
      const saveButton = document.createElement('button');
      saveButton.type = 'button';
      saveButton.textContent = t('saveDocument');
      this.saveButton = saveButton;
      saveButton.addEventListener('click', () => void this.saveNow());
      this.statusNode = document.createElement('span');
      this.reloadButton = document.createElement('button');
      this.reloadButton.type = 'button';
      this.reloadButton.textContent = t('reloadDocument');
      this.reloadButton.hidden = true;
      this.reloadButton.addEventListener('click', () => void this.reloadFromDisk());
      this.searchControls = document.createElement('div');
      this.searchControls.className = 'document-search-controls';
      this.searchControls.hidden = true;
      this.searchInput = document.createElement('input');
      this.searchInput.type = 'search';
      this.searchInput.setAttribute('aria-label', t('searchPlaceholder'));
      this.searchInput.placeholder = t('searchPlaceholder');
      this.searchInput.addEventListener('input', () => this.selectSearchMatch(0));
      this.searchInput.addEventListener('keydown', (event) => {
        if (event.key === 'Enter') {
          event.preventDefault();
          this.selectSearchMatch(event.shiftKey ? -1 : 1);
        } else if (event.key === 'Escape') {
          this.closeSearch();
        }
      });
      const previousMatch = document.createElement('button');
      previousMatch.type = 'button';
      previousMatch.textContent = '↑';
      previousMatch.dataset.labelKey = 'previousMatch';
      previousMatch.setAttribute('aria-label', t('previousMatch'));
      previousMatch.addEventListener('click', () => this.selectSearchMatch(-1));
      const nextMatch = document.createElement('button');
      nextMatch.type = 'button';
      nextMatch.textContent = '↓';
      nextMatch.dataset.labelKey = 'nextMatch';
      nextMatch.setAttribute('aria-label', t('nextMatch'));
      nextMatch.addEventListener('click', () => this.selectSearchMatch(1));
      const closeSearch = document.createElement('button');
      closeSearch.type = 'button';
      closeSearch.textContent = '×';
      closeSearch.dataset.labelKey = 'closeSearch';
      closeSearch.setAttribute('aria-label', t('closeSearch'));
      closeSearch.addEventListener('click', this.closeSearch);
      this.searchCount = document.createElement('span');
      this.searchControls.append(this.searchInput, previousMatch, nextMatch, this.searchCount, closeSearch);
      toolbar.append(...this.formatButtons, this.modeButton, findButton, saveButton, this.statusNode, this.reloadButton);
      this.body = document.createElement('div');
      this.body.className = 'document-body';
      this.element.append(toolbar, this.searchControls, this.body);
      window.addEventListener('tworkspace-locale-change', this.onLocaleChange);
      this.api.onDidParametersChange((params) => {
        scheduleSessionSave();
        const nextPath = typeof params.relativePath === 'string' ? params.relativePath : undefined;
        const nextEditable = params.mode === 'edit';
        const viewMissing = !!nextPath && this.body?.childElementCount === 0;
        if (this.path !== nextPath || (nextPath && (!this.contentLoaded || viewMissing) && this.loadingPath !== nextPath)) {
          const sequence = ++this.navigationSequence;
          void this.navigateTo(nextPath, nextEditable, sequence);
        } else if (this.editable !== nextEditable) {
          this.editable = nextEditable;
          this.applyEditableMode();
        }
      });
      this.api.onDidActiveChange(({ isActive }) => {
        if (!isActive || this.disposed) return;
        const params = this.api?.getParameters() ?? {};
        const path = typeof params.relativePath === 'string' ? params.relativePath : undefined;
        const mode = params.mode === 'edit';
        const viewMissing = !!path && this.body?.childElementCount === 0;
        if (this.path !== path || (path && (!this.contentLoaded || viewMissing) && this.loadingPath !== path)) {
          const sequence = ++this.navigationSequence;
          void this.openDocument(path, mode, sequence);
        }
      });
      void this.openDocument(
        typeof parameters.params?.relativePath === 'string' ? parameters.params.relativePath : undefined,
        parameters.params?.mode === 'edit',
      );
    }

    dispose() {
      this.disposed = true;
      window.removeEventListener('tworkspace-locale-change', this.onLocaleChange);
      void this.flushRecovery();
      this.clearTimers();
      this.destroyEditor();
      this.disposeViewersLater();
    }

    private readonly toggleMode = () => {
      if (!this.path || !this.api) return;
      this.api.updateParameters({ ...this.api.getParameters(), mode: this.editable ? 'read' : 'edit' });
    };

    private readonly onLocaleChange = () => {
      this.findButton && (this.findButton.textContent = t('findInDocument'));
      this.saveButton && (this.saveButton.textContent = t('saveDocument'));
      this.reloadButton && (this.reloadButton.textContent = t('reloadDocument'));
      this.searchButton && (this.searchButton.title = t('findInDocument'));
      if (this.searchInput) {
        this.searchInput.placeholder = t('searchPlaceholder');
        this.searchInput.setAttribute('aria-label', t('searchPlaceholder'));
      }
      for (const button of this.element.querySelectorAll<HTMLButtonElement>('[data-label-key]')) {
        const label = button.dataset.labelKey as MessageKey | undefined;
        if (label) button.setAttribute('aria-label', t(label));
      }
      this.updateModeLabel();
      this.pdfViewer?.updateLocale();
      this.epubViewer?.updateLocale();
      if (!this.path) this.setStatus(t('editorPlaceholder'));
    };

    private async navigateTo(path: string | undefined, editable: boolean, sequence: number) {
      await this.flushRecovery();
      if (this.dirty) await this.saveNow();
      if (this.dirty) await this.flushRecovery();
      if (this.dirty && !this.failedConflict) await this.saveNow();
      if (this.disposed || sequence !== this.navigationSequence) return;
      await this.openDocument(path, editable);
    }

    private destroyEditor() {
      if (!this.editor) return;
      this.editor.dom.removeEventListener('keydown', this.readOnlyKeydown, true);
      for (const eventName of ['beforeinput', 'paste', 'drop']) {
        this.editor.dom.removeEventListener(eventName, this.readOnlyInput, true);
      }
      this.editor.scrollDOM.removeEventListener('scroll', this.onScroll);
      this.editor.destroy();
      this.editor = undefined;
    }

    private disposeViewersLater() {
      const pdfViewer = this.pdfViewer;
      const epubViewer = this.epubViewer;
      this.pdfViewer = undefined;
      this.epubViewer = undefined;
      if (!pdfViewer && !epubViewer) return;
      const cleanup = () => {
        pdfViewer?.dispose();
        epubViewer?.dispose();
      };
      const idleWindow = window as Window & {
        requestIdleCallback?: (callback: () => void, options?: { timeout: number }) => number;
      };
      if (idleWindow.requestIdleCallback) idleWindow.requestIdleCallback(cleanup, { timeout: 1500 });
      else window.setTimeout(cleanup, 0);
    }

    private readonly onScroll = () => {
      if (this.scrollSaveTimer) clearTimeout(this.scrollSaveTimer);
      this.scrollSaveTimer = setTimeout(() => this.saveViewState(), 300);
    };

    private saveViewState() {
      if (!this.api || !this.editor) return;
      const parameters = this.api.getParameters();
      const selection = this.editor.state.selection.main;
      this.api.updateParameters({
        ...parameters,
        scrollTop: this.editor.scrollDOM.scrollTop,
        selectionAnchor: selection.anchor,
        selectionHead: selection.head,
      });
      scheduleSessionSave();
    }

    private applyFormatting(prefix: string, suffix: string, block: boolean) {
      const editor = this.editor;
      if (!editor || !this.editable) return;
      const { from, to } = editor.state.selection.main;
      const selected = editor.state.sliceDoc(from, to);
      const lineStart = block ? editor.state.doc.lineAt(from).from : from;
      const before = block ? editor.state.sliceDoc(lineStart, from) : '';
      const insertion = `${before}${prefix}${selected}${suffix}`;
      editor.dispatch({
        changes: { from: lineStart, to, insert: insertion },
        selection: { anchor: lineStart + before.length + prefix.length, head: lineStart + before.length + prefix.length + selected.length },
        scrollIntoView: true,
      });
      editor.focus();
    }

    private readonly openSearch = () => {
      if (!this.editor || !this.searchInput || !this.searchControls) return;
      this.searchControls.hidden = false;
      this.searchInput.focus();
      this.searchInput.select();
    };

    private readonly closeSearch = () => {
      if (this.searchControls) this.searchControls.hidden = true;
      this.editor?.focus();
    };

    private selectSearchMatch(direction: number) {
      const editor = this.editor;
      const query = this.searchInput?.value ?? '';
      if (!editor || !this.searchCount) return;
      if (!query) {
        this.searchCount.textContent = '';
        editor.dispatch({ selection: { anchor: editor.state.selection.main.head } });
        return;
      }
      const text = editor.state.doc.toString();
      const matches: number[] = [];
      const escapedQuery = query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      const matcher = new RegExp(escapedQuery, 'giu');
      for (const match of text.matchAll(matcher)) matches.push(match.index ?? 0);
      if (!matches.length) {
        this.searchCount.textContent = '0';
        editor.dispatch({ selection: { anchor: editor.state.selection.main.head } });
        return;
      }
      const selection = editor.state.selection.main;
      let index = matches.findIndex((position) => position === selection.from);
      if (index < 0) {
        index = matches.findIndex((position) => position > selection.from);
        if (index < 0) index = 0;
      } else {
        index = (index + direction + matches.length) % matches.length;
      }
      const start = matches[index];
      editor.dispatch({ selection: { anchor: start, head: start + query.length }, scrollIntoView: true });
      editor.focus();
      this.searchCount.textContent = `${index + 1} ${t('matchesOf')} ${matches.length}`;
    }

    private async openDocument(path: string | undefined, editable: boolean, expectedSequence?: number) {
      this.clearTimers();
      this.destroyEditor();
      this.disposeViewersLater();
      this.path = path;
      this.contentLoaded = false;
      this.loadingPath = path;
      this.editable = editable;
      this.baseline = undefined;
      this.dirty = false;
      this.externalChange = false;
      this.failedConflict = false;
      this.lastRevision = 0;
      if (this.reloadButton) this.reloadButton.hidden = true;
      if (!this.body) return;
      this.body.replaceChildren();
      this.body.classList.remove('document-open-body');
      this.applyEditableMode();
      if (!path) {
        this.setStatus(t('editorPlaceholder'));
        this.contentLoaded = true;
        this.loadingPath = undefined;
        return;
      }
      try {
        const extension = path.split('.').pop()?.toLowerCase();
        if (extension === 'pdf' || extension === 'epub') {
          const bytes = await invoke<ArrayBuffer>('read_project_binary', {
            projectPath: projectSummary!.path,
            relativePath: path,
          });
          if (this.disposed || this.path !== path || !this.body || (expectedSequence !== undefined && expectedSequence !== this.navigationSequence)) return;
          const file = new File([bytes], path.split('/').pop() ?? path, {
            type: extension === 'pdf' ? 'application/pdf' : 'application/epub+zip',
          });
          this.body.classList.add('document-open-body');
          if (extension === 'pdf') {
            this.pdfViewer = new PdfViewer(t);
            this.body.replaceChildren(this.pdfViewer.element);
            await this.pdfViewer.open(file);
          } else {
            this.epubViewer = new EpubViewer(t);
            this.body.replaceChildren(this.epubViewer.element);
            await this.epubViewer.open(file);
          }
          if (this.path === path) this.setStatus(t('documentReadOnly'));
          this.contentLoaded = true;
          this.loadingPath = undefined;
          return;
        }
        const doc = await invoke<{ content: string; modified_unix_ms: number }>('read_project_document', {
          projectPath: projectSummary!.path,
          relativePath: path,
        });
        if (this.disposed || this.path !== path || !this.body || (expectedSequence !== undefined && expectedSequence !== this.navigationSequence)) return;
        this.baseline = doc.content;
        this.lastRevision = doc.modified_unix_ms;
        let initialContent = doc.content;
        const drafts = await invoke<RecoveryDraft[]>('get_recovery_drafts', { projectPath: projectSummary!.path });
        if (this.disposed || this.path !== path || (expectedSequence !== undefined && expectedSequence !== this.navigationSequence)) return;
        const draft = drafts.find((candidate) => candidate.relative_path === path);
        if (draft) {
          const restore = window.confirm(t('recoveryPrompt').replace('{path}', path));
          if (restore) {
            initialContent = draft.content;
            this.dirty = initialContent !== this.baseline;
            this.failedConflict = false;
            this.setStatus(t('recoveryRestored'));
            if (!this.dirty) await invoke('delete_recovery_draft', { projectPath: projectSummary!.path, relativePath: path });
          } else {
            await invoke('delete_recovery_draft', { projectPath: projectSummary!.path, relativePath: path });
          }
        }
        const host = document.createElement('div');
        host.className = 'editor-host';
        this.body.replaceChildren(host);
        this.editor = new EditorView({
          doc: initialContent,
          extensions: [
            basicSetup,
            ...(path.toLowerCase().endsWith('.txt') ? [] : [markdown()]),
            EditorView.updateListener.of((update) => {
              if (update.docChanged && this.editable) this.onDocumentChanged();
              if (update.selectionSet) this.saveViewState();
            }),
            EditorView.domEventHandlers({
              keydown: (event) => {
                if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') {
                  event.preventDefault();
                  this.openSearch();
                  return true;
                }
                if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
                  event.preventDefault();
                  void this.saveNow();
                  return true;
                }
                return false;
              },
            }),
          ],
          parent: host,
        });
        this.editor.dom.addEventListener('keydown', this.readOnlyKeydown, true);
        for (const eventName of ['beforeinput', 'paste', 'drop']) {
          this.editor.dom.addEventListener(eventName, this.readOnlyInput, true);
        }
        this.editor.scrollDOM.addEventListener('scroll', this.onScroll, { passive: true });
        const parameters = this.api?.getParameters() ?? {};
        if (typeof parameters.scrollTop === 'number' && Number.isFinite(parameters.scrollTop)) this.editor.scrollDOM.scrollTop = Math.max(0, parameters.scrollTop);
        if (typeof parameters.selectionAnchor === 'number' && typeof parameters.selectionHead === 'number') {
          const length = this.editor.state.doc.length;
          this.editor.dispatch({ selection: {
            anchor: Math.max(0, Math.min(length, parameters.selectionAnchor)),
            head: Math.max(0, Math.min(length, parameters.selectionHead)),
          } });
        }
        this.applyEditableMode();
        this.contentLoaded = true;
        this.loadingPath = undefined;
        this.setStatus(this.dirty ? t('documentDirty') : t('documentSaved'));
        this.revisionTimer = setInterval(() => void this.checkExternalRevision(path), 2500);
        if (this.dirty) this.schedulePersistence();
      } catch (error) {
        if (this.loadingPath === path) this.loadingPath = undefined;
        if (this.path === path && this.body) this.setStatus(documentErrorText(error));
      }
    }

    private applyEditableMode() {
      const supported = !!this.path && /\.(md|markdown|txt)$/i.test(this.path);
      if (!supported) this.editable = false;
      if (this.editor) this.editor.contentDOM.contentEditable = String(this.editable);
      this.updateModeLabel();
      if (this.modeButton) this.modeButton.disabled = !supported;
      for (const button of this.formatButtons) button.disabled = !this.editable || !supported;
      if (this.saveButton) this.saveButton.disabled = !this.editable || !supported;
      if (this.findButton) this.findButton.disabled = !this.path;
      if (this.reloadButton && !this.externalChange) this.reloadButton.hidden = true;
    }

    private updateModeLabel() {
      if (this.modeButton) this.modeButton.textContent = this.editable ? t('documentEditable') : t('documentReadOnly');
    }

    private onDocumentChanged() {
      this.dirty = true;
      this.setStatus(t('documentDirty'));
      this.schedulePersistence();
    }

    private schedulePersistence() {
      if (!this.editable || !this.path || !this.editor || this.failedConflict) return;
      if (this.saveTimer) clearTimeout(this.saveTimer);
      if (this.recoveryTimer) clearTimeout(this.recoveryTimer);
      this.recoveryTimer = setTimeout(() => void this.flushRecovery(), 350);
      this.saveTimer = setTimeout(() => void this.saveNow(), 1100);
    }

    private flushRecovery(): Promise<void> {
      if (this.recoveryTimer) clearTimeout(this.recoveryTimer);
      this.recoveryTimer = undefined;
      if (!this.dirty || !this.path || !this.editor || !projectSummary) return Promise.resolve();
      const sequence = ++this.recoverySequence;
      const projectPath = projectSummary.path;
      const relativePath = this.path;
      const content = this.editor.state.doc.toString();
      this.recoveryInFlight = this.recoveryInFlight.then(async () => {
        if (sequence !== this.recoverySequence) return;
        await invoke('set_recovery_draft', { projectPath, relativePath, content }).catch(() => undefined);
      });
      return this.recoveryInFlight;
    }

    private async saveNow() {
      if (this.saveInFlight) {
        await this.saveInFlight;
        return;
      }
      this.saveInFlight = this.performSave();
      try { await this.saveInFlight; }
      finally { this.saveInFlight = undefined; }
    }

    private async performSave() {
      if (this.saveTimer) clearTimeout(this.saveTimer);
      this.saveTimer = undefined;
      if (!this.dirty || !this.path || !this.editor || !projectSummary || this.failedConflict) return;
      const editor = this.editor;
      const path = this.path;
      const projectPath = projectSummary.path;
      const baseline = this.baseline;
      const content = editor.state.doc.toString();
      this.setStatus(t('documentSaving'));
      try {
        const saved = await invoke<{ content: string; modified_unix_ms: number }>('write_project_document', {
          projectPath,
          relativePath: path,
          expectedContent: baseline,
          content,
        });
        if (this.path !== path || this.editor !== editor) {
          if (this.disposed && editor.state.doc.toString() === content) {
            await this.recoveryInFlight;
            await invoke('delete_recovery_draft', { projectPath, relativePath: path }).catch(() => undefined);
          }
          return;
        }
        this.baseline = saved.content;
        this.lastRevision = saved.modified_unix_ms;
        this.dirty = editor.state.doc.toString() !== content;
        this.setStatus(this.dirty ? t('documentDirty') : t('documentSaved'));
        if (this.dirty) this.schedulePersistence();
        else {
          if (this.recoveryTimer) clearTimeout(this.recoveryTimer);
          await this.recoveryInFlight;
          await invoke('delete_recovery_draft', { projectPath, relativePath: path });
        }
      } catch (error) {
        this.failedConflict = String(error) === 'external_change_conflict';
        if (this.failedConflict) this.flushRecovery();
        this.setStatus(documentErrorText(error));
      }
    }

    private async checkExternalRevision(path: string) {
      if (this.disposed || this.path !== path || !projectSummary || !this.lastRevision) return;
      try {
        const revision = await invoke<number>('get_project_document_revision', {
          projectPath: projectSummary.path,
          relativePath: path,
        });
        if (revision === this.lastRevision || this.path !== path) return;
        this.lastRevision = revision;
        this.externalChange = true;
        if (this.dirty) {
          this.failedConflict = true;
          void this.flushRecovery();
          this.setStatus(t('documentConflict'));
          if (this.reloadButton) this.reloadButton.hidden = false;
        } else {
          this.setStatus(t('fileModified'));
          if (this.reloadButton) this.reloadButton.hidden = false;
        }
      } catch {
        this.setStatus(t('documentUnavailable'));
      }
    }

    private async reloadFromDisk() {
      if (!this.path || !projectSummary) return;
      if (this.dirty && !window.confirm(t('conflictDiscardPrompt'))) return;
      if (this.dirty) {
        await invoke('delete_recovery_draft', { projectPath: projectSummary.path, relativePath: this.path }).catch(() => undefined);
      }
      this.dirty = false;
      await this.openDocument(this.path, this.editable);
      if (this.reloadButton) this.reloadButton.hidden = true;
    }

    private setStatus(message: string) {
      if (this.statusNode) this.statusNode.textContent = message;
    }

    private clearTimers() {
      if (this.saveTimer) clearTimeout(this.saveTimer);
      if (this.recoveryTimer) clearTimeout(this.recoveryTimer);
      if (this.revisionTimer) clearInterval(this.revisionTimer);
      this.saveTimer = undefined;
      this.recoveryTimer = undefined;
      this.revisionTimer = undefined;
      if (this.scrollSaveTimer) clearTimeout(this.scrollSaveTimer);
      this.scrollSaveTimer = undefined;
    }
  }

  function effectiveTheme() {
    return themeMode === 'system'
      ? (window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')
      : themeMode;
  }

  function dockviewTheme() {
    return effectiveTheme() === 'dark' ? themeDark : themeLight;
  }

  function applyTheme() {
    document.documentElement.dataset.theme = effectiveTheme();
    dockviewApi?.updateOptions({ theme: dockviewTheme() });
  }

  async function persistSettings() {
    const settings: GlobalSettings = { schema_version: 1, locale, theme: themeMode, recent_projects: recentProjects.slice(0, 10) };
    try { await invoke('set_global_settings', { settings }); }
    catch { localStorage.setItem('tworkspace-global-settings', JSON.stringify(settings)); }
  }

  async function loadSettings() {
    try {
      const settings = await invoke<GlobalSettings>('get_global_settings');
      locale = settings.locale;
      themeMode = settings.theme;
      recentProjects = settings.recent_projects.map(String);
    } catch {
      try {
        const settings = JSON.parse(localStorage.getItem('tworkspace-global-settings') ?? '{}') as Partial<GlobalSettings>;
        if (settings.locale === 'ru' || settings.locale === 'en') locale = settings.locale;
        if (settings.theme === 'system' || settings.theme === 'light' || settings.theme === 'dark') themeMode = settings.theme;
        if (Array.isArray(settings.recent_projects)) recentProjects = settings.recent_projects.map(String).slice(0, 10);
      } catch { /* Use defaults. */ }
    }
    applyTheme();
  }

  async function chooseLocale(value: string) {
    if (value !== 'ru' && value !== 'en') return;
    locale = value;
    window.dispatchEvent(new Event('tworkspace-locale-change'));
    await persistSettings();
  }

  async function chooseTheme(value: string) {
    if (value !== 'system' && value !== 'light' && value !== 'dark') return;
    themeMode = value;
    applyTheme();
    await persistSettings();
  }

  async function refreshProjectTree() {
    if (!projectSummary) return;
    try {
      entries = await invoke<ProjectEntry[]>('list_project_documents', { projectPath: projectSummary.path });
    } catch {
      entries = [];
    }
  }

  function addPanel(relativePath?: string, mode: 'read' | 'edit' = 'read') {
    if (!dockviewApi) return;
    if (dockviewApi.panels.length >= 8) {
      documentStatus = t('panelLimit');
      return;
    }
    const referencePanel = dockviewApi.activePanel?.id ?? dockviewApi.panels[0]?.id;
    let id: string;
    do { id = `document-panel-${++panelSequence}`; }
    while (dockviewApi.panels.some((panel) => panel.id === id));
    const panelOptions = {
      id,
      title: relativePath?.split('/').pop() ?? t('newDocumentTab'),
      component: 'document',
      params: { relativePath, mode },
    };
    if (referencePanel) dockviewApi.addPanel({ ...panelOptions, position: { referencePanel, direction: 'right' } });
    else dockviewApi.addPanel(panelOptions);
    dockviewApi.panels.forEach((panel) => { panel.api.group.locked = true; });
  }

  function openProjectEntry(entry: ProjectEntry) {
    if (entry.directory) return;
    if (!/\.(md|markdown|txt|pdf|epub)$/i.test(entry.relative_path)) {
      documentStatus = t('documentUnsupported');
      return;
    }
    documentStatus = '';
    const mode = entry.relative_path.startsWith('translations/') ? 'edit' : 'read';
    const category = entry.relative_path.startsWith('translations/')
      ? 'translations'
      : entry.relative_path.startsWith('originals/') ? 'originals' : undefined;
    const preferredId = category === 'translations' ? 'translation' : category === 'originals' ? 'original' : undefined;
    const panels = dockviewApi?.panels ?? [];
    const preferredPanel = preferredId ? panels.find((panel) => panel.id === preferredId) : undefined;
    const matchingPanel = category
      ? panels.find((panel) => String(panel.api.getParameters().relativePath ?? '').startsWith(`${category}/`))
      : undefined;
    let panel = preferredPanel ?? matchingPanel ?? dockviewApi?.activePanel;
    const activePath = String(panel?.api.getParameters().relativePath ?? '');
    const activeCategory = activePath.startsWith('translations/') ? 'translations'
      : activePath.startsWith('originals/') ? 'originals' : undefined;
    if (category && activeCategory && activeCategory !== category && !preferredPanel && !matchingPanel) {
      addPanel(entry.relative_path, mode);
      return;
    }
    if (!panel) {
      addPanel(entry.relative_path, mode);
      return;
    }
    panel.api.setTitle(entry.name);
    panel.api.updateParameters({ relativePath: entry.relative_path, mode });
    panel.api.setActive();
  }

  async function importDocuments() {
    if (!projectSummary) return;
    const selected = await openNativeDialog({
      multiple: true,
      filters: [{ name: t('supportedFormats'), extensions: ['txt', 'md', 'markdown', 'pdf', 'epub'] }],
      title: t('importDocuments'),
    });
    const sources = selected ? (Array.isArray(selected) ? selected : [selected]) : [];
    for (const sourcePath of sources) {
      let targetName: string | null = null;
      while (true) {
        try {
          const imported = await invoke<{ relative_path: string }>('import_project_file', {
            projectPath: projectSummary.path,
            sourcePath,
            targetName,
          });
          await refreshProjectTree();
          documentStatus = t('importComplete');
          openProjectEntry({ relative_path: imported.relative_path, name: imported.relative_path.split('/').pop()!, directory: false });
          break;
        } catch (error) {
          if (String(error) !== 'import_destination_exists') {
            documentStatus = documentErrorText(error);
            break;
          }
          const currentName = sourcePath.split(/[\\/]/).pop() ?? '';
          const suggested = window.prompt(t('importDuplicatePrompt'), currentName);
          if (!suggested?.trim()) break;
          targetName = suggested.trim();
        }
      }
    }
  }

  function openExportDialog() {
    const chapters = entries.filter((entry) => !entry.directory
      && entry.relative_path.startsWith('translations/')
      && /\.(md|markdown|txt)$/i.test(entry.relative_path));
    exportChapters = chapters.map((chapter) => ({ ...chapter, selected: true }));
    exportTitle = projectSummary?.manifest.name ?? '';
    exportFileName = 'complete_book';
    exportFormat = 'md';
    exportDialogOpen = true;
    void tick().then(() => document.getElementById('export-title-input')?.focus());
  }

  function moveExportChapter(index: number, direction: -1 | 1) {
    const target = index + direction;
    if (target < 0 || target >= exportChapters.length) return;
    const updated = [...exportChapters];
    [updated[index], updated[target]] = [updated[target], updated[index]];
    exportChapters = updated;
  }

  async function exportSelectedChapters() {
    if (!projectSummary || exportBusy) return;
    const selected = exportChapters.filter((chapter) => chapter.selected);
    const title = exportTitle.trim();
    const baseName = exportFileName.trim().replace(/\.(md|markdown|txt|pdf|epub)$/i, '');
    if (!selected.length) { documentStatus = t('exportChooseChapters'); return; }
    if (!title) { documentStatus = t('exportTitleRequired'); return; }
    if (!baseName || /[\\/:*?"<>|]/.test(baseName) || baseName.endsWith('.') || baseName.endsWith(' ')) {
      documentStatus = t('exportInvalidName');
      return;
    }
    exportBusy = true;
    try {
      const chapters = await Promise.all(selected.map(async (chapter) => {
        const document = await invoke<{ content: string }>('read_project_document', {
          projectPath: projectSummary!.path,
          relativePath: chapter.relative_path,
        });
        return { title: chapter.name.replace(/\.(md|markdown|txt)$/i, ''), content: document.content };
      }));
      const bytes = await buildExport(title, chapters, exportFormat);
      const relativePath = `exports/${baseName}.${exportFormat}`;
      const write = (overwrite: boolean) => invoke<void>('write_project_export', bytes, {
        headers: {
          'x-tworkspace-project': encodeURIComponent(projectSummary!.path),
          'x-tworkspace-relative-path': encodeURIComponent(relativePath),
          'x-tworkspace-overwrite': String(overwrite),
        },
      });
      try {
        await write(false);
      } catch (error) {
        if (String(error) !== 'export_destination_exists') throw error;
        if (!window.confirm(t('exportOverwritePrompt').replace('{name}', relativePath))) return;
        await write(true);
      }
      await refreshProjectTree();
      documentStatus = t('exportComplete');
      exportDialogOpen = false;
    } catch (error) {
      documentStatus = String(error) === 'export_destination_exists' ? t('exportDestinationExists') : t('exportFailed');
    } finally {
      exportBusy = false;
    }
  }

  function createMarkdown() {
    if (!projectSummary) return;
    const name = window.prompt(t('documentCreateName'))?.trim();
    if (!name) return;
    if (/[\\/]/.test(name) || name === '.' || name === '..') {
      documentStatus = t('documentInvalidName');
      return;
    }
    const filename = name.toLowerCase().endsWith('.md') ? name : `${name}.md`;
    const relativePath = `translations/${filename}`;
    void invoke('write_project_document', {
      projectPath: projectSummary.path,
      relativePath,
      expectedContent: null,
      content: '',
    }).then(async () => {
      await refreshProjectTree();
      addPanel(relativePath, 'edit');
    }).catch((error) => {
      documentStatus = documentErrorText(error);
    });
  }

  function scheduleSessionSave() {
    if (sessionSaveTimer) clearTimeout(sessionSaveTimer);
    sessionSaveTimer = setTimeout(() => {
      if (!projectSummary || !dockviewApi) return;
      const session: WorkspaceSession = { schema_version: 1, layout: dockviewApi.toJSON() as unknown as Record<string, unknown> };
      void invoke('set_workspace_session', { projectPath: projectSummary.path, session }).catch(() => {
        documentStatus = t('sessionSaveError');
      });
    }, 350);
  }

  async function enterProject(summary: ProjectSummary) {
    projectSummary = summary;
    await loadSettings();
    await refreshProjectTree();
    const session = await invoke<WorkspaceSession>('get_workspace_session', { projectPath: summary.path }).catch(() => null);
    await tick();
    dockviewApi?.dispose();
    dockviewApi = createDockview(dockHost!, { theme: dockviewTheme(), createComponent: () => new DocumentPanel() });
    if (session?.layout) {
      try { dockviewApi.fromJSON(session.layout); }
      catch { dockviewApi.clear(); }
    }
    if (dockviewApi.panels.length === 0) {
      dockviewApi.addPanel({ id: 'original', title: t('treeOriginals'), component: 'document', params: { mode: 'read' } });
      dockviewApi.addPanel({ id: 'translation', title: t('treeTranslations'), component: 'document', params: { mode: 'edit' }, position: { referencePanel: 'original', direction: 'right' } });
    }
    dockviewApi.panels.forEach((panel) => { panel.api.group.locked = true; });
    dockviewApi.onDidLayoutChange(scheduleSessionSave);
    scheduleSessionSave();
    applyTheme();
    if (treeRefreshTimer) clearInterval(treeRefreshTimer);
    treeRefreshTimer = setInterval(() => void refreshProjectTree(), 5000);
  }

  async function createProject() {
    if (projectBusy) return;
    projectBusy = true;
    projectError = '';
    try {
      const parentPath = await openNativeDialog({ directory: true, multiple: false, title: t('projectParent') });
      if (typeof parentPath !== 'string') return;
      const summary = await invoke<ProjectSummary>('create_project', { parentPath, name: projectName });
      await enterProject(summary);
    } catch (error) { projectError = projectErrorText(error); }
    finally { projectBusy = false; }
  }

  async function openProject(path?: string) {
    if (projectBusy) return;
    projectBusy = true;
    projectError = '';
    try {
      const selectedPath = path ?? await openNativeDialog({ directory: true, multiple: false, title: t('projectSelect') });
      if (typeof selectedPath !== 'string') return;
      const summary = await invoke<ProjectSummary>('open_project', { path: selectedPath });
      await enterProject(summary);
    } catch (error) { projectError = projectErrorText(error); }
    finally { projectBusy = false; }
  }

  onMount(() => {
    void loadSettings();
    applyTheme();
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    const onThemeChange = () => { if (themeMode === 'system') applyTheme(); };
    media.addEventListener('change', onThemeChange);
    return () => {
      media.removeEventListener('change', onThemeChange);
      if (treeRefreshTimer) clearInterval(treeRefreshTimer);
      if (sessionSaveTimer) clearTimeout(sessionSaveTimer);
      dockviewApi?.dispose();
      dockviewApi = undefined;
    };
  });
</script>

<svelte:head><title>T Workspace</title></svelte:head>

<div class="app-shell">
  <header class="topbar">
    <div class="brand-mark" aria-hidden="true">T</div>
    <div class="brand-copy"><strong>T Workspace</strong><span>{t('subtitle')}</span></div>
    {#if projectSummary}<nav aria-label={t('menuProject')}><button class="menu-item menu-item--active">{t('menuProject')}</button><button class="menu-item" disabled>{t('menuEdit')}</button><button class="menu-item" disabled>{t('menuView')}</button></nav>{/if}
    <div class="global-options">
      <label><span>{t('language')}</span><select aria-label={t('language')} value={locale} onchange={(event) => void chooseLocale(event.currentTarget.value)}><option value="ru">Русский</option><option value="en">English</option></select></label>
      <label><span>{t('theme')}</span><select aria-label={t('theme')} value={themeMode} onchange={(event) => void chooseTheme(event.currentTarget.value)}><option value="system">{t('themeSystem')}</option><option value="light">{t('themeLight')}</option><option value="dark">{t('themeDark')}</option></select></label>
    </div>
  </header>

  {#if !projectSummary}
    <main class="project-start"><section class="project-card" aria-labelledby="project-start-title">
      <h1 id="project-start-title">T Workspace</h1><p>{t('subtitle')}</p>
      <label class="project-name-field"><span>{t('projectName')}</span><input bind:value={projectName} placeholder={t('projectNamePlaceholder')} maxlength="240" /></label>
      <div class="project-actions"><button class="toolbar-action toolbar-action--primary" onclick={createProject} disabled={projectBusy || !projectName.trim()}>{projectBusy ? t('projectCreating') : t('projectCreate')}</button><button class="toolbar-action" onclick={() => void openProject()} disabled={projectBusy}>{projectBusy ? t('projectOpening') : t('projectOpen')}</button></div>
      {#if projectError}<p class="project-error" role="alert">{projectError}</p>{/if}
      <section class="recent-projects" aria-labelledby="recent-projects-title"><h2 id="recent-projects-title">{t('projectRecent')}</h2>{#if recentProjects.length}{#each recentProjects as path (path)}<button class="recent-project" onclick={() => void openProject(path)} disabled={projectBusy}>{path}</button>{/each}{:else}<p>{t('projectRecentEmpty')}</p>{/if}</section>
    </section></main>
  {:else}
    <main class="workspace">
      <aside class="project-rail" aria-label={projectSummary.manifest.name}>
        <div class="rail-heading"><span>{projectSummary.manifest.name}</span><button class="icon-action" title={t('refreshTree')} onclick={() => void refreshProjectTree()}>↻</button></div>
      <div class="file-tree" aria-label={t('projectFiles')}>
          {#each ['originals', 'translations', 'exports'] as folder}
            <button class="tree-group tree-group-button" aria-expanded={expandedFolders[folder]} onclick={() => expandedFolders = { ...expandedFolders, [folder]: !expandedFolders[folder] }}><span class="tree-caret">{expandedFolders[folder] ? '⌄' : '›'}</span>{folder === 'originals' ? t('treeOriginals') : folder === 'translations' ? t('treeTranslations') : t('treeExports')}</button>
            {#if expandedFolders[folder]}
              {#each entries.filter((entry) => entry.relative_path.startsWith(`${folder}/`)) as entry (entry.relative_path)}
                {#if entry.directory}<div class="tree-subfolder" style={`padding-left:${10 + entry.relative_path.split('/').length * 12}px`}>› {entry.name}</div>{:else}<button class="tree-file" title={entry.relative_path} onclick={() => openProjectEntry(entry)} style={`padding-left:${10 + entry.relative_path.split('/').length * 12}px`}>▤ {entry.name}</button>{/if}
              {/each}
              {#if !entries.some((entry) => entry.relative_path.startsWith(`${folder}/`))}<div class="tree-empty">{t('treeEmpty')}</div>{/if}
            {/if}
          {/each}
        </div>
        <div class="rail-actions"><button class="toolbar-action" onclick={importDocuments}>{t('importDocuments')}</button><button class="toolbar-action" onclick={openExportDialog}>{t('assembleExport')}</button><button class="toolbar-action" onclick={createMarkdown}>{t('newMarkdown')}</button></div>
        <div class="rail-footer"><span class="status-dot"></span> {t('localPrototype')}</div>
      </aside>
      <section class="work-area" aria-label={t('workspace')}>
        <div class="work-toolbar"><div><span class="toolbar-caption">{t('workspace')}</span><span class="toolbar-separator">/</span><span>{projectSummary.manifest.name}</span></div><button class="toolbar-action" onclick={createMarkdown}>{t('newMarkdown')}</button><button class="toolbar-action" onclick={() => addPanel(undefined, 'read')}>{t('newDocumentTab')}</button></div>
        <div class="dock-host" bind:this={dockHost}></div>
        <footer class="statusbar"><span class="saved-indicator"><span class="status-dot"></span>{documentStatus || t('sessionAutosaved')}</span><span>{t('stage')}</span></footer>
      </section>
    </main>
  {/if}
  {#if exportDialogOpen}
    <div class="modal-backdrop">
      <dialog open class="export-dialog" aria-labelledby="export-dialog-title" onkeydown={(event) => { if (event.key === 'Escape' && !exportBusy) exportDialogOpen = false; }}>
        <h2 id="export-dialog-title">{t('assembleExport')}</h2>
        <label class="export-field"><span>{t('exportTitle')}</span><input id="export-title-input" bind:value={exportTitle} maxlength="240" /></label>
        <div class="export-options">
          <label class="export-field"><span>{t('exportFileName')}</span><input bind:value={exportFileName} maxlength="220" /></label>
          <label class="export-field"><span>{t('exportFormat')}</span><select bind:value={exportFormat}><option value="md">Markdown</option><option value="txt">TXT</option><option value="pdf">PDF</option><option value="epub">EPUB</option></select></label>
        </div>
        <h3>{t('exportChapters')}</h3>
        {#if exportChapters.length}
          <ol class="export-chapter-list">
            {#each exportChapters as chapter, index (chapter.relative_path)}
              <li>
                <label><input type="checkbox" bind:checked={chapter.selected} /><span>{chapter.name}</span></label>
                <div><button type="button" aria-label={t('moveChapterUp')} onclick={() => moveExportChapter(index, -1)} disabled={index === 0}>↑</button><button type="button" aria-label={t('moveChapterDown')} onclick={() => moveExportChapter(index, 1)} disabled={index === exportChapters.length - 1}>↓</button></div>
              </li>
            {/each}
          </ol>
        {:else}<p class="export-empty">{t('exportNoChapters')}</p>{/if}
        <div class="export-dialog-actions"><button class="toolbar-action" onclick={() => exportDialogOpen = false} disabled={exportBusy}>{t('cancel')}</button><button class="toolbar-action toolbar-action--primary" onclick={() => void exportSelectedChapters()} disabled={exportBusy || !exportChapters.length}>{exportBusy ? t('exportInProgress') : t('export')}</button></div>
      </dialog>
    </div>
  {/if}
</div>
