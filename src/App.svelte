<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { open as openNativeDialog } from '@tauri-apps/plugin-dialog';
  import { createDockview, themeDark, themeLight, type IContentRenderer, type GroupPanelPartInitParameters } from 'dockview';
  import { EditorView, basicSetup } from 'codemirror';
  import { StateEffect, StateField } from '@codemirror/state';
  import { Decoration, ViewPlugin, type DecorationSet } from '@codemirror/view';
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
  let dictionaryOpen = $state(false);
  let translationOpen = $state(false);
  let translationMode = $state<'selection' | 'document'>('selection');
  let translationProvider = $state<'google' | 'deepl' | 'libretranslate' | 'ai'>('google');
  let libreTranslateUrl = $state('http://127.0.0.1:5000');
  let persistedLibreTranslateUrl = $state('http://127.0.0.1:5000');
  type LocalTranslatorConfig = { id: string; name: string; base_url: string; model_label: string; timeout_seconds: number; max_text_bytes: number; request_delay_ms: number };
  let localTranslators = $state<LocalTranslatorConfig[]>([{ id: 'local-default', name: 'Local server', base_url: 'http://127.0.0.1:5000', model_label: '', timeout_seconds: 120, max_text_bytes: 100000, request_delay_ms: 0 }]);
  let selectedLocalTranslatorId = $state('local-default');
  let localTranslatorName = $state('Local server');
  let localTranslatorModel = $state('');
  let localTranslatorTimeout = $state(120);
  let localTranslatorMaxText = $state(100000);
  let localTranslatorDelay = $state(0);
  let localTranslatorKeys = $state<Record<string, string>>({});
  let translationApiKey = $state('');
  let translationForce = $state(false);
  let translationSourceLanguage = $state('auto');
  let translationTargetLanguage = $state('ru');
  let translationError = $state('');
  let translationNotice = $state('');
  let translationResult = $state('');
  let translationTaskId = $state('');
  let translationBusy = $state(false);
  let translationTesting = $state(false);
  let aiSettingsOpen = $state(false);
  let aiProviders = $state<AiProviderConfig[]>([]);
  let aiPrompts = $state<AiPromptTemplate[]>([]);
  let selectedAiProviderId = $state('');
  let aiDraft = $state<AiProviderConfig>(defaultAiProvider('openai'));
  let aiApiKey = $state('');
  let aiKeyPersist = $state(true);
  let aiKeyStatus = $state<AiKeyStatus>('missing');
  let aiModels = $state<string[]>([]);
  let aiTesting = $state(false);
  let aiSettingsError = $state('');
  let aiSettingsNotice = $state('');
  let selectedAiPromptId = $state('');
  let aiPromptDraft = $state<AiPromptTemplate>(defaultAiPrompt());
  let aiPromptError = $state('');
  let aiPromptNotice = $state('');
  let aiIncludeContext = $state(false);
  let aiTaskId = $state('');
  let aiContextMenu = $state<{ x: number; y: number; text: string; previous: string; next: string } | null>(null);
  let projectReaderFontSize = $state<number | null>(null);
  let unlistenAi: UnlistenFn | undefined;
  let proofreadingOpen = $state(false);
  let proofreadingPromptId = $state('');
  let proofreadingScope = $state({ punctuation: true, spelling: true, grammar: true, comprehensive: true });
  let proofreadingOriginal = $state('');
  let proofreadingResult = $state('');
  let proofreadingChanges = $state<TextChange[]>([]);
  let proofreadingSelectedIds = $state<number[]>([]);
  let proofreadingTaskId = $state('');
  let proofreadingBusy = $state(false);
  let proofreadingError = $state('');
  let proofreadingNotice = $state('');
  let proofreadingFrom = 0;
  let proofreadingTo = 0;
  let proofreadingDocLength = 0;
  let proofreadingPath = '';
  let activeEditorView: EditorView | undefined;
  let activeEditorPath = $state('');
  let selectedRange = $state<{ from: number; to: number } | null>(null);
  let historyOpen = $state(false);
  let historyPath = $state('');
  let historyVersions = $state<VersionSummary[]>([]);
  let historySelectedVersionId = $state('');
  let historyComment = $state('');
  let historyBusy = $state(false);
  let historyError = $state('');
  let historyNotice = $state('');
  let historyLimitWarning = $state(false);
  let pendingHistoryRestore = $state<VersionSummary | null>(null);
  let linkDialogOpen = $state(false);
  let linkPath = $state('');
  let links = $state<DocumentLink[]>([]);
  let linkCandidates = $state<string[]>([]);
  let linkTargetPath = $state('');
  let linkBusy = $state(false);
  let linkError = $state('');
  let linkNotice = $state('');
  let selectedLinkId = $state('');
  let linkBlocks = $state<BlockLink[]>([]);
  let historyExitOpen = $state(false);
  let historyExitPending = $state<PendingHistoryDocument[]>([]);
  let historyExitComment = $state('');
  let historyExitRemember = $state(false);
  let historyExitBusy = $state(false);
  let historyExitError = $state('');
  let historyExitPolicy = $state<HistoryExitPolicy>('ask');
  let allowWindowClose = false;
  let closeHandled = false;
  let linkHoverTimer: ReturnType<typeof setTimeout> | undefined;
  let lastLinkKey = '';
  const linkedPaths = new Set<string>();
  let translationLanguages = $state<Array<{ code: string; name: string }>>([]);
  let translationBlockSize = $state(4000);
  let translationInterval = $state(1000);
  let translationJobs = $state<TranslationJob[]>([]);
  let activeTranslationJob = $state('');
  let dictionaryBusy = $state(false);
  let dictionaryEntries = $state<DictionaryEntry[]>([]);
  let globalDictionaryEntries = $state<GlobalDictionaryEntry[]>([]);
  let dictionaryQuery = $state('');
  let dictionarySourceFilter = $state('');
  let dictionaryTargetFilter = $state('');
  let dictionaryTagFilter = $state('');
  let dictionaryDraft = $state<DictionaryEntry>(emptyDictionaryEntry());
  let dictionaryDraftProjectPath = $state('');
  let dictionaryScope = $state<'project' | 'all'>('project');
  let dictionaryAvailableTags = $state<string[]>(['name']);
  let dictionaryHighlightTags = $state<string[]>(['name']);
  let dictionaryError = $state('');
  let dictionaryNotice = $state('');
  let dictionaryImportIssues = $state<Array<{ row: number; code: string; message: string; existing_entry_id: number | null }>>([]);
  let selectedText = $state('');
  let selectedPreviousParagraph = $state('');
  let selectedNextParagraph = $state('');
  let selectedDocumentPath = $state('');
  let dictionaryHighlightEntries: DictionaryEntry[] = [];
  let dictionarySourceLanguages = $derived([...new Set(dictionaryHighlightEntries.map((entry) => entry.source_language))].sort());
  let dictionaryTargetLanguages = $derived([...new Set(dictionaryHighlightEntries.map((entry) => entry.target_language))].sort());
  let dictionaryHighlightRevision = 0;
  let cachedHighlightRevision = -1;
  let cachedHighlightMatcher: RegExp | undefined;
  let cachedHighlightTranslations = new Map<string, string>();
  let cachedHighlightMaxLength = 0;
  const dictionaryHighlightEffect = StateEffect.define<number>();
  const dictionaryMatchesEffect = StateEffect.define<DictionaryTextMatch[]>();
  const dictionaryEditors = new Set<EditorView>();
  const documentPanels = new Set<DocumentPanel>();
  const linkHighlightEffect = StateEffect.define<{ from: number; to: number } | null>();
  const linkHighlightField = StateField.define<DecorationSet>({
    create: () => Decoration.none,
    update(value, transaction) {
      for (const effect of transaction.effects) {
        if (!effect.is(linkHighlightEffect)) continue;
        const range = effect.value;
        return range ? Decoration.set([Decoration.mark({ class: 'linked-paragraph-highlight' }).range(range.from, range.to)]) : Decoration.none;
      }
      return value.map(transaction.changes);
    },
    provide: (field) => EditorView.decorations.from(field),
  });
  let entries = $state<ProjectEntry[]>([]);
  let expandedFolders = $state<Record<string, boolean>>({ originals: true, translations: true, exports: true });
  let documentStatus = $state('');
  let dockviewApi: ReturnType<typeof createDockview> | undefined;
  let panelSequence = 2;
  let treeRefreshTimer: ReturnType<typeof setInterval> | undefined;
  let sessionSaveTimer: ReturnType<typeof setTimeout> | undefined;
  let unlistenTranslation: UnlistenFn | undefined;

  type ProjectSummary = { path: string; manifest: { schema_version: number; name: string } };
  type AiProviderKind = 'openai' | 'ollama' | 'compatible';
  type AiProviderConfig = { id: string; name: string; kind: AiProviderKind; base_url: string; model: string; use_dictionary: boolean; streaming: boolean; timeout_seconds: number };
  type AiPromptCategory = 'translation' | 'proofreading' | 'other';
  type AiPromptTemplate = { id: string; name: string; instruction: string; category: AiPromptCategory; use_dictionary: boolean; include_context: boolean; show_in_context_menu: boolean };
  type AiConnectionResult = { models: string[]; models_supported: boolean };
  type AiKeyStatus = 'stored' | 'session' | 'missing';
  type AiKeySaveResult = { persisted: boolean; fallback_reason: string | null };
  type AiEvent = { task_id: string; status: string; delta: string | null; text: string | null; error_code: string | null; retry_after_seconds: number | null; cached: boolean };
  type TextChange = { id: number; old_start: number; old_end: number; old_text: string; new_text: string };
  type GlobalSettings = { schema_version: number; locale: Locale; theme: 'system' | 'light' | 'dark'; recent_projects: string[]; libretranslate_url: string; local_translators?: LocalTranslatorConfig[]; ai_providers?: AiProviderConfig[] };
  type HistoryExitPolicy = 'ask' | 'always' | 'never';
  type ProjectSettings = { schema_version: number; reader_font_size_px: number | null; ai_prompts?: AiPromptTemplate[]; history_exit_policy?: HistoryExitPolicy };
  type DocumentRecord = { id: string; relative_path: string; status: string; created_unix_ms: number; updated_unix_ms: number };
  type VersionSummary = { id: string; document_id: string; parent_id: string | null; comment: string; created_unix_ms: number; content_hash: string; is_base: boolean; changes: TextChange[] };
  type PendingHistoryDocument = { relative_path: string; document_id: string; added: number; removed: number; at_limit: boolean };
  type DocumentLink = { id: string; source_document_id: string; target_document_id: string; source_path: string; target_path: string; created_unix_ms: number };
  type BlockLink = { id: number; link_id: string; source_start: number; source_end: number; target_start: number; target_end: number; confidence: number; origin: string };
  type LinkTarget = { target_path: string; target_start: number; target_end: number; confidence: number; origin: string };
  type ProjectEntry = { relative_path: string; name: string; directory: boolean };
  type RecoveryDraft = { relative_path: string; content: string; saved_unix_ms: number };
  type WorkspaceSession = { schema_version: number; layout: Record<string, unknown> | null };
  type DictionaryEntry = { id: number | null; expression: string; translation: string; additional_values: string[]; source_language: string; target_language: string; context: string; source_document: string; source_chapter: string; note: string; tags: string[]; created_unix_ms: number; modified_unix_ms: number };
  type DictionaryImportReport = { imported: number; duplicates: number; issues: Array<{ row: number; code: string; message: string; existing_entry_id: number | null }> };
  type GlobalDictionaryEntry = { project_path: string; project_name: string; entry: DictionaryEntry };
  type DictionaryTextMatch = { start: number; end: number; translation: string };
  type TranslationJob = { id: string; source_path: string; output_path: string; source_hash: string; source_language: string; target_language: string; provider: 'google' | 'deepl' | 'libretranslate'; provider_config_id: string; provider_url: string; timeout_seconds: number; max_text_bytes: number; status: string; total_blocks: number; completed_blocks: number; failed_blocks: number; failed_block_ordinals: number[]; error_code: string | null; retry_after_unix_ms: number | null; created_unix_ms: number };
  type TranslationEvent = { task_id: string; job_id: string | null; status: string; translated_text: string | null; error_code: string | null; retry_after_seconds: number | null; completed_blocks: number | null; total_blocks: number | null; output_path: string | null };
  let dictionaryRows = $derived(dictionaryScope === 'all' ? globalDictionaryEntries : dictionaryEntries.map((entry) => ({ project_path: projectSummary?.path ?? '', project_name: projectSummary?.manifest.name ?? '', entry })));
  function emptyDictionaryEntry(expression = ''): DictionaryEntry { return { id: null, expression, translation: '', additional_values: [], source_language: 'en', target_language: 'ru', context: '', source_document: '', source_chapter: '', note: '', tags: ['name'], created_unix_ms: 0, modified_unix_ms: 0 }; }
  function defaultAiProvider(kind: AiProviderKind = 'openai'): AiProviderConfig {
    const base_url = kind === 'openai' ? 'https://api.openai.com/v1' : kind === 'ollama' ? 'http://127.0.0.1:11434' : 'http://127.0.0.1:1234/v1';
    const name = kind === 'openai' ? 'OpenAI' : kind === 'ollama' ? 'Ollama' : 'Compatible';
    return { id: `ai-${crypto.randomUUID()}`, name, kind, base_url, model: '', use_dictionary: true, streaming: true, timeout_seconds: 120 };
  }
  function defaultAiPrompt(): AiPromptTemplate {
    return { id: `prompt-${crypto.randomUUID()}`, name: 'Translation', instruction: 'Translate the following text into {{target_language}}.\n\n{{selected_text}}', category: 'translation', use_dictionary: true, include_context: false, show_in_context_menu: true };
  }
  function defaultProofreadingPrompt(): AiPromptTemplate {
    return { id: `prompt-${crypto.randomUUID()}`, name: 'Proofreading', instruction: 'Proofread the following text. Preserve the author\'s meaning, names and Markdown. Return only the corrected text without commentary.\n\n{{selected_text}}', category: 'proofreading', use_dictionary: true, include_context: false, show_in_context_menu: true };
  }
  function aiProviderKindName(kind: AiProviderKind) { return kind === 'openai' ? 'OpenAI' : kind === 'ollama' ? 'Ollama' : 'Compatible'; }
  function aiPromptCategories(): Array<{ value: AiPromptCategory; label: string }> { return [{ value: 'translation', label: t('aiPromptTranslation') }, { value: 'proofreading', label: t('aiPromptProofreading') }, { value: 'other', label: t('aiPromptOther') }]; }
  function aiKeyStatusText(status: AiKeyStatus) { return status === 'stored' ? t('aiKeyStored') : status === 'session' ? t('aiKeySession') : t('aiKeyMissing'); }
  function aiErrorText(error: unknown) {
    const code = String(error).split(':')[0];
    if (code === 'ai_auth_error') return t('aiErrorAuth');
    if (code === 'ai_forbidden') return t('aiErrorForbidden');
    if (code === 'ai_quota') return t('aiErrorQuota');
    if (code === 'ai_network_error') return t('aiErrorNetwork');
    if (code === 'ai_provider_error') return t('aiErrorProvider');
    if (code === 'ai_model_or_endpoint_not_found') return t('aiErrorModel');
    if (code === 'ai_invalid_config' || code === 'ai_invalid_endpoint' || code === 'ai_invalid_request') return t('aiErrorInvalidConfig');
    if (code.startsWith('ai_prompt_')) return t('aiErrorPrompt');
    if (code === 'ai_key_too_long' || code === 'keychain_unavailable') return t('aiErrorKey');
    if (code === 'ai_empty_response') return t('aiErrorEmpty');
    return t('aiErrorGeneric');
  }
  function activeAiProvider() { return aiProviders.find((provider) => provider.id === selectedAiProviderId) ?? aiProviders[0]; }
  function activeAiPrompt() { return aiPrompts.find((prompt) => prompt.id === selectedAiPromptId) ?? aiPrompts.find((prompt) => prompt.category === 'translation'); }
  const dictionaryHighlightPlugin = ViewPlugin.fromClass(class {
    decorations: DecorationSet = Decoration.none;
    morphologyMatches: DictionaryTextMatch[] = [];
    private morphologyTimer?: ReturnType<typeof setTimeout>;
    private morphologyRequest = 0;
    private destroyed = false;
    update(update: import('@codemirror/view').ViewUpdate) {
      for (const transaction of update.transactions) {
        for (const effect of transaction.effects) if (effect.is(dictionaryMatchesEffect)) this.morphologyMatches = effect.value;
      }
      const changed = update.docChanged || update.viewportChanged || update.transactions.some((transaction) => transaction.effects.some((effect) => effect.is(dictionaryHighlightEffect) || effect.is(dictionaryMatchesEffect)));
      if (changed) {
        this.rebuild(update.view);
        if (update.docChanged || update.viewportChanged || update.transactions.some((transaction) => transaction.effects.some((effect) => effect.is(dictionaryHighlightEffect)))) this.scheduleMorphology(update.view);
      }
    }
    constructor(view: EditorView) { this.rebuild(view); this.scheduleMorphology(view); }
    destroy() { this.destroyed = true; this.morphologyRequest++; if (this.morphologyTimer) clearTimeout(this.morphologyTimer); }
    private scheduleMorphology(view: EditorView) {
      if (this.morphologyTimer) clearTimeout(this.morphologyTimer);
      const request = ++this.morphologyRequest;
      const projectPath = projectSummary?.path;
      if (!projectPath) return;
      this.morphologyTimer = setTimeout(async () => {
        const ranges = view.visibleRanges.slice(0, 64).map(({ from, to }) => ({ start: from, text: view.state.doc.sliceString(from, to) }));
        if (ranges.reduce((size, range) => size + range.text.length, 0) > 120_000) return;
        try {
          const matches = await invoke<DictionaryTextMatch[]>('find_dictionary_text_matches', { projectPath, ranges });
          if (!this.destroyed && request === this.morphologyRequest) view.dispatch({ effects: dictionaryMatchesEffect.of(matches) });
        } catch { /* Exact-match highlighting remains available when morphology fails. */ }
      }, 180);
    }
    private rebuild(view: EditorView) {
      if (cachedHighlightRevision !== dictionaryHighlightRevision) {
        const entries = dictionaryHighlightEntries.filter((entry) => entry.tags.some((tag) => dictionaryHighlightTags.includes(tag)) && entry.expression.trim());
        const unique = [...new Map(entries.map((entry) => [entry.expression.toLocaleLowerCase(), entry])).values()];
        const sorted = unique.sort((a, b) => b.expression.length - a.expression.length);
        const escape = (value: string) => value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
        cachedHighlightMatcher = sorted.length ? new RegExp(`(^|[^\\p{L}\\p{M}\\p{N}_])(${sorted.map((entry) => escape(entry.expression.trim())).join('|')})(?=$|[^\\p{L}\\p{M}\\p{N}_])`, 'giu') : undefined;
        cachedHighlightTranslations = new Map(unique.map((entry) => [entry.expression.toLocaleLowerCase(), entry.translation]));
        cachedHighlightMaxLength = Math.max(0, ...unique.map((entry) => entry.expression.length));
        cachedHighlightRevision = dictionaryHighlightRevision;
      }
      const matcher = cachedHighlightMatcher;
      if (!matcher) { this.decorations = Decoration.none; return; }
      const ranges: Array<{ from: number; to: number; value: ReturnType<typeof Decoration.mark> }> = [];
      for (const visible of view.visibleRanges) {
        const scanFrom = Math.max(0, visible.from - cachedHighlightMaxLength - 1);
        const scanTo = Math.min(view.state.doc.length, visible.to + cachedHighlightMaxLength + 1);
        const text = view.state.doc.sliceString(scanFrom, scanTo);
        matcher.lastIndex = 0;
        for (const match of text.matchAll(matcher)) {
          if (match.index === undefined) continue;
          const from = scanFrom + match.index + match[1].length;
          const to = from + match[2].length;
          if (from < visible.from || from >= visible.to) continue;
          const translation = cachedHighlightTranslations.get(match[2].toLocaleLowerCase()) ?? '';
          ranges.push({ from, to, value: Decoration.mark({ class: 'dictionary-term-highlight', attributes: translation ? { title: translation } : {} }) });
        }
      }
      const byRange = new Map<string, ReturnType<typeof Decoration.mark>>();
      for (const { from, to, value } of ranges) byRange.set(`${from}:${to}`, value);
      for (const match of this.morphologyMatches) {
        if (match.start < 0 || match.end > view.state.doc.length || match.start >= match.end) continue;
        const key = `${match.start}:${match.end}`;
        if (!byRange.has(key)) byRange.set(key, Decoration.mark({ class: 'dictionary-term-highlight', attributes: match.translation ? { title: match.translation } : {} }));
      }
      this.decorations = Decoration.set([...byRange].map(([key, value]) => { const [from, to] = key.split(':').map(Number); return value.range(from, to); }), true);
    }
  }, { decorations: (value) => value.decorations });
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
    if (code === 'document_too_large') return t('documentTooLarge');
    if (code === 'unsupported_format') return t('documentUnsupported');
    return t('documentError');
  }

  function translationErrorText(error: unknown) {
    const code = String(error).split(':')[0];
    const match = String(error).match(/^translation_retry_after:(\d+)/);
    if (match) return t('translationRetryAfter').replace('{seconds}', match[1]);
    if (code === 'translation_auth_error') return t('translationAuthError');
    if (code === 'translation_quota' || code === 'translation_quota_or_permission') return t('translationQuota');
    if (code === 'translation_network_error') return t('translationNetworkError');
    if (code === 'translation_output_exists') return t('translationOutputExists');
    if (code === 'translation_output_conflict') return t('translationOutputConflict');
    if (code === 'translation_output_error') return t('translationOutputError');
    if (code === 'translation_source_changed') return t('translationSourceChanged');
    if (code === 'translation_text_document_required') return t('translationTextOnly');
    if (code === 'translation_invalid_endpoint') return t('translationInvalidEndpoint');
    return t('translationError');
  }

  function chooseTranslationProvider(value: string) {
    if (value !== 'google' && value !== 'deepl' && value !== 'libretranslate' && value !== 'ai') return;
    translationProvider = value;
    translationLanguages = [];
    if (value === 'ai') {
      if (!selectedAiProviderId && aiProviders.length) selectedAiProviderId = aiProviders[0].id;
      if (!selectedAiPromptId) selectedAiPromptId = aiPrompts.find((prompt) => prompt.category === 'translation')?.id ?? '';
      void loadAiKeyStatus();
    }
  }

  function openTranslation(mode: 'selection' | 'document') {
    translationMode = mode;
    if (mode === 'document') selectedDocumentPath = String(dockviewApi?.activePanel?.api.getParameters().relativePath ?? '');
    translationProvider = 'google';
    translationError = '';
    translationNotice = '';
    translationResult = '';
    translationForce = false;
    translationOpen = true;
    void refreshTranslationJobs();
  }

  async function refreshTranslationJobs() {
    if (!projectSummary) return;
    try { translationJobs = await invoke<TranslationJob[]>('list_translation_jobs', { projectPath: projectSummary.path }); }
    catch { translationJobs = []; }
  }

  function newTranslationTaskId() { return `translation-${Date.now()}-${Math.random().toString(16).slice(2)}`; }

  function activeTranslationKey(provider = translationProvider, endpoint = libreTranslateUrl, configId = selectedLocalTranslatorId) {
    if (provider !== 'libretranslate') return translationApiKey;
    const config = localTranslators.find((item) => item.id === configId) ?? localTranslators.find((item) => item.base_url === endpoint);
    return config ? (localTranslatorKeys[config.id] ?? '') : '';
  }

  function activeLocalConfig() { return localTranslators.find((config) => config.id === selectedLocalTranslatorId); }

  async function startSelectedTranslation() {
    if (translationProvider === 'ai') return startAiTranslation();
    if (!projectSummary || !selectedText.trim() || (translationProvider !== 'libretranslate' && !translationApiKey.trim())) return;
    translationError = '';
    translationNotice = '';
    translationBusy = true;
    translationTaskId = newTranslationTaskId();
    try {
      await invoke('start_selected_translation', {
        projectPath: projectSummary.path,
        taskId: translationTaskId,
        request: { provider: translationProvider, source_language: translationSourceLanguage, target_language: translationTargetLanguage, text: selectedText, api_key: activeTranslationKey(), provider_url: libreTranslateUrl, provider_config_id: translationProvider === 'libretranslate' ? selectedLocalTranslatorId : '', timeout_seconds: translationProvider === 'libretranslate' ? (activeLocalConfig()?.timeout_seconds ?? 120) : 45, max_text_bytes: translationProvider === 'libretranslate' ? (activeLocalConfig()?.max_text_bytes ?? 100000) : 100000, force: translationForce },
      });
    } catch (error) { translationBusy = false; translationError = translationErrorText(error); }
  }

  async function createAndStartFullTranslation(retryFailed = false, jobId?: string, retryOrdinal?: number) {
    if (translationProvider === 'ai') return;
    const selectedJob = jobId ? translationJobs.find((item) => item.id === jobId) : undefined;
    const effectiveProvider = selectedJob?.provider ?? translationProvider;
    const effectiveEndpoint = selectedJob?.provider_url ?? libreTranslateUrl;
    const apiKey = activeTranslationKey(effectiveProvider, effectiveEndpoint, selectedJob?.provider_config_id);
    if (!projectSummary || (!selectedDocumentPath && !jobId) || (effectiveProvider !== 'libretranslate' && !apiKey.trim())) return;
    translationError = '';
    translationNotice = '';
    translationBusy = true;
    try {
      let job: TranslationJob;
      if (jobId) job = translationJobs.find((item) => item.id === jobId)!;
      else {
        job = await invoke<TranslationJob>('create_full_translation_job', {
          projectPath: projectSummary.path, sourcePath: selectedDocumentPath,
          sourceLanguage: translationSourceLanguage, targetLanguage: translationTargetLanguage,
          options: {
            provider: translationProvider, providerConfigId: translationProvider === 'libretranslate' ? selectedLocalTranslatorId : '', providerUrl: libreTranslateUrl,
            timeoutSeconds: translationProvider === 'libretranslate' ? (activeLocalConfig()?.timeout_seconds ?? 120) : 45,
            maxTextBytes: translationProvider === 'libretranslate' ? (activeLocalConfig()?.max_text_bytes ?? 100000) : 100000,
            blockSize: Math.max(1, Math.min(10000, translationProvider === 'libretranslate' ? Math.floor((activeLocalConfig()?.max_text_bytes ?? 100000) / 4) : 100000, Number(translationBlockSize) || 4000)),
          },
        });
        await refreshProjectTree();
      }
      activeTranslationJob = job.id;
      translationTaskId = job.id;
      await invoke('start_full_translation_job', {
        projectPath: projectSummary.path, jobId: job.id,
        options: { apiKey, retryFailed, retryOrdinal: retryOrdinal ?? null, intervalMs: Math.max(0, Math.min(60000, Number(translationInterval) || 0), effectiveProvider === 'libretranslate' ? (selectedJob ? (localTranslators.find((item) => item.id === selectedJob.provider_config_id)?.request_delay_ms ?? 0) : (activeLocalConfig()?.request_delay_ms ?? 0)) : 0) },
      });
      await refreshTranslationJobs();
    } catch (error) { translationBusy = false; translationError = translationErrorText(error); await refreshTranslationJobs(); }
  }

  async function stopTranslation(status: 'paused' | 'cancelled') {
    if (!projectSummary || !activeTranslationJob) return;
    try { await invoke('stop_full_translation_job', { projectPath: projectSummary.path, jobId: activeTranslationJob, status }); }
    catch (error) { translationError = translationErrorText(error); }
    translationBusy = false;
    translationNotice = status === 'paused' ? t('translationPaused') : t('translationCancelled');
    await refreshTranslationJobs();
    await refreshProjectTree();
  }

  async function cancelSelectedTranslation() {
    if (translationProvider === 'ai') {
      if (!aiTaskId) return;
      try { await invoke('cancel_ai_translation', { taskId: aiTaskId }); }
      catch (error) { translationError = aiErrorText(error); }
      translationBusy = false;
      aiTaskId = '';
      translationNotice = t('translationCancelled');
      return;
    }
    if (!translationTaskId) return;
    try { await invoke('cancel_translation_task', { taskId: translationTaskId }); }
    catch (error) { translationError = translationErrorText(error); }
    translationBusy = false;
    translationNotice = t('translationCancelled');
  }

  async function testTranslationConnection() {
    if (translationProvider === 'ai') {
      const provider = activeAiProvider();
      if (!provider) { translationError = t('aiNoProviders'); return; }
      translationTesting = true;
      translationError = '';
      translationNotice = '';
      try {
        const result = await invoke<AiConnectionResult>('ai_test_connection', { config: provider, apiKey: '' });
        if (result.models.length && !provider.model.trim()) {
          const updated = { ...provider, model: result.models[0] };
          aiProviders = aiProviders.map((item) => item.id === updated.id ? updated : item);
          void persistSettings();
        }
        translationNotice = result.models_supported ? `${t('aiConnectionOk')} · ${result.models.join(', ')}` : `${t('aiConnectionOk')} · ${t('aiModelsUnsupported')}`;
      } catch (error) { translationError = aiErrorText(error); }
      finally { translationTesting = false; }
      return;
    }
    if (translationProvider !== 'libretranslate' && !translationApiKey.trim()) return;
    translationTesting = true;
    translationError = '';
    translationNotice = '';
    try {
      translationLanguages = await invoke<Array<{ code: string; name: string }>>('test_translation_connection', { provider: translationProvider, apiKey: activeTranslationKey(), providerUrl: libreTranslateUrl, timeoutSeconds: translationProvider === 'libretranslate' ? (activeLocalConfig()?.timeout_seconds ?? 120) : 45 });
      if (translationProvider === 'libretranslate' && translationLanguages.length) {
        const available = new Set(translationLanguages.map((language) => language.code));
        if (!available.has(translationTargetLanguage)) translationTargetLanguage = translationLanguages[0].code;
        if (translationSourceLanguage !== 'auto' && !available.has(translationSourceLanguage)) translationSourceLanguage = translationLanguages[0].code;
      }
      translationNotice = translationProvider === 'libretranslate' ? `${t('translationConnectionOk')} · ${translationLanguages.map((language) => language.code).join(', ')}` : t('translationConnectionOk');
    } catch (error) { translationError = translationErrorText(error); }
    finally { translationTesting = false; }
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
      documentPanels.add(this);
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
        let nextPath = typeof params.relativePath === 'string' && params.relativePath ? params.relativePath : undefined;
        const nextEditable = params.mode === 'edit';
        if (!nextPath && this.path) {
          nextPath = this.path;
          this.api?.updateParameters({ ...params, relativePath: this.path });
        }
        const viewMissing = !!nextPath && this.body?.childElementCount === 0;
        if (this.path === nextPath && this.contentLoaded && viewMissing) {
          this.restoreRenderedView();
        } else if (this.path !== nextPath || (nextPath && !this.contentLoaded && this.loadingPath !== nextPath)) {
          const sequence = ++this.navigationSequence;
          void this.navigateTo(nextPath, nextEditable, sequence);
        } else if (this.editable !== nextEditable) {
          this.editable = nextEditable;
          this.applyEditableMode();
        }
      });
      void this.openDocument(
        typeof parameters.params?.relativePath === 'string' ? parameters.params.relativePath : undefined,
        parameters.params?.mode === 'edit',
      );
    }

    dispose() {
      this.disposed = true;
      documentPanels.delete(this);
      window.removeEventListener('tworkspace-locale-change', this.onLocaleChange);
      void this.flushRecovery();
      this.clearTimers();
      this.destroyEditor();
      this.disposeViewersLater();
    }

    panelPath() {
      return this.path ?? '';
    }

    async flushSave() {
      if (this.dirty && !this.failedConflict) await this.saveNow();
    }

    hasUnsavedChanges() {
      return this.dirty || this.failedConflict;
    }

    async refreshFromDisk() {
      if (!this.path || !this.editable) return;
      await this.reloadFromDisk();
    }

    highlightLink(from: number, to: number) {
      if (!this.editor) return;
      const length = this.editor.state.doc.length;
      const safeFrom = Math.max(0, Math.min(from, length));
      const safeTo = Math.max(0, Math.min(to, length));
      if (safeFrom >= safeTo) return;
      this.editor.dispatch({ effects: linkHighlightEffect.of({ from: safeFrom, to: safeTo }) });
    }

    clearLinkHighlight() {
      this.editor?.dispatch({ effects: linkHighlightEffect.of(null) });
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
      if (this.disposed || sequence !== this.navigationSequence) return;
      if (this.dirty) await this.saveNow();
      if (this.disposed || sequence !== this.navigationSequence) return;
      if (this.dirty) await this.flushRecovery();
      if (this.disposed || sequence !== this.navigationSequence) return;
      if (this.dirty && !this.failedConflict) await this.saveNow();
      if (this.disposed || sequence !== this.navigationSequence) return;
      await this.openDocument(path, editable, sequence);
    }

    private destroyEditor() {
      if (!this.editor) return;
      this.editor.dom.removeEventListener('keydown', this.readOnlyKeydown, true);
      for (const eventName of ['beforeinput', 'paste', 'drop']) {
        this.editor.dom.removeEventListener(eventName, this.readOnlyInput, true);
      }
      this.editor.scrollDOM.removeEventListener('scroll', this.onScroll);
      this.editor.destroy();
      dictionaryEditors.delete(this.editor);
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

    private restoreRenderedView() {
      if (!this.body || this.body.childElementCount > 0) return;
      const retainedView = this.editor?.dom.parentElement ?? this.pdfViewer?.element ?? this.epubViewer?.element;
      if (retainedView) this.body.append(retainedView);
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
      if (expectedSequence !== undefined && (this.disposed || expectedSequence !== this.navigationSequence)) return;
      if (!path && this.path) {
        this.api?.updateParameters({ ...(this.api.getParameters() ?? {}), relativePath: this.path });
        return;
      }
      this.clearTimers();
      this.destroyEditor();
      this.disposeViewersLater();
      this.path = path;
      selectedDocumentPath = path ?? '';
      selectedText = '';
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
            dictionaryHighlightPlugin,
            linkHighlightField,
            ...(path.toLowerCase().endsWith('.txt') ? [] : [markdown()]),
            EditorView.updateListener.of((update) => {
              if (update.docChanged && this.editable) this.onDocumentChanged();
              if (update.selectionSet) {
                this.saveViewState();
                aiContextMenu = null;
                const { from, to } = update.state.selection.main;
                activeEditorView = update.view;
                activeEditorPath = this.path ?? '';
                selectedRange = from < to ? { from, to } : null;
                selectedText = from < to ? update.state.doc.sliceString(from, to) : '';
                if (from < to) {
                  const before = update.state.doc.sliceString(Math.max(0, from - 4000), from);
                  const after = update.state.doc.sliceString(to, Math.min(update.state.doc.length, to + 4000));
                  selectedPreviousParagraph = (before.split(/\n\s*\n/).pop() ?? '').trim().slice(-2000);
                  selectedNextParagraph = (after.split(/\n\s*\n/)[0] ?? '').trim().slice(0, 2000);
                } else {
                  selectedPreviousParagraph = '';
                  selectedNextParagraph = '';
                }
                selectedDocumentPath = this.path ?? '';
              }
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
              contextmenu: (event, view) => {
                const { from, to } = view.state.selection.main;
                if (from >= to) return false;
                const text = view.state.doc.sliceString(from, to);
                if (!text.trim()) return false;
                activeEditorView = view;
                activeEditorPath = this.path ?? '';
                selectedRange = { from, to };
                const before = view.state.doc.sliceString(Math.max(0, from - 4000), from);
                const after = view.state.doc.sliceString(to, Math.min(view.state.doc.length, to + 4000));
                aiContextMenu = {
                  x: event.clientX,
                  y: event.clientY,
                  text,
                  previous: (before.split(/\n\s*\n/).pop() ?? '').trim().slice(-2000),
                  next: (after.split(/\n\s*\n/)[0] ?? '').trim().slice(0, 2000),
                };
                event.preventDefault();
                return true;
              },
              mousemove: (event, view) => {
                const position = view.posAtCoords({ x: event.clientX, y: event.clientY });
                if (position !== null) scheduleLinkHighlight(this.path ?? '', position);
                return false;
              },
              mouseleave: () => {
                clearAllLinkHighlights();
                return false;
              },
            }),
          ],
          parent: host,
        });
        this.editor.dom.addEventListener('focusin', () => {
          if (!this.editor) return;
          activeEditorView = this.editor;
          activeEditorPath = this.path ?? '';
          const { from, to } = this.editor.state.selection.main;
          selectedRange = from < to ? { from, to } : null;
        });
        this.editor.dom.addEventListener('keydown', this.readOnlyKeydown, true);
        dictionaryEditors.add(this.editor);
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

  function globalSettings(): GlobalSettings {
    return { schema_version: 1, locale, theme: themeMode, recent_projects: recentProjects.slice(0, 10), libretranslate_url: persistedLibreTranslateUrl, local_translators: localTranslators, ai_providers: aiProviders };
  }

  async function persistSettings() {
    const settings = globalSettings();
    try { await invoke('set_global_settings', { settings }); }
    catch { localStorage.setItem('tworkspace-global-settings', JSON.stringify(settings)); }
  }

  async function persistAiSettings() {
    await invoke('set_global_settings', { settings: globalSettings() });
  }

  function isValidLibreTranslateUrl(value: string) {
    const raw = value.trim();
    if (!raw || raw.length > 2048 || raw.includes('?') || raw.includes('#')) return false;
    try {
      const url = new URL(raw);
      return (url.protocol === 'http:' || url.protocol === 'https:') && !!url.hostname && !url.username && !url.password;
    } catch { return false; }
  }

  function saveLibreTranslateUrl() {
    const candidate = libreTranslateUrl.trim();
    if (!isValidLibreTranslateUrl(candidate)) {
      translationError = t('translationInvalidEndpoint');
      return;
    }
    libreTranslateUrl = candidate;
    persistedLibreTranslateUrl = candidate;
    translationError = '';
    void persistSettings();
  }

  function selectLocalTranslator(id: string) {
    const config = localTranslators.find((item) => item.id === id);
    if (!config) return;
    selectedLocalTranslatorId = id;
    localTranslatorName = config.name;
    localTranslatorModel = config.model_label;
    localTranslatorTimeout = config.timeout_seconds;
    localTranslatorMaxText = config.max_text_bytes;
    localTranslatorDelay = config.request_delay_ms;
    libreTranslateUrl = config.base_url;
    persistedLibreTranslateUrl = config.base_url;
  }

  function saveLocalTranslator() {
    const url = libreTranslateUrl.trim();
    if (!isValidLibreTranslateUrl(url)) { translationError = t('translationInvalidEndpoint'); return; }
    const current = localTranslators.find((item) => item.id === selectedLocalTranslatorId);
    const config: LocalTranslatorConfig = { id: current?.id ?? `local-${crypto.randomUUID()}`, name: localTranslatorName.trim() || t('translationLocalDefaultName'), base_url: url, model_label: localTranslatorModel.trim(), timeout_seconds: Math.max(1, Math.min(600, Number(localTranslatorTimeout) || 120)), max_text_bytes: Math.max(256, Math.min(1000000, Number(localTranslatorMaxText) || 100000)), request_delay_ms: Math.max(0, Math.min(60000, Number(localTranslatorDelay) || 0)) };
    localTranslators = current ? localTranslators.map((item) => item.id === current.id ? config : item) : [...localTranslators, config];
    selectedLocalTranslatorId = config.id;
    persistedLibreTranslateUrl = url;
    translationError = '';
    void persistSettings();
  }

  function addLocalTranslator() {
    const config: LocalTranslatorConfig = { id: `local-${crypto.randomUUID()}`, name: t('translationLocalDefaultName'), base_url: 'http://127.0.0.1:5000', model_label: '', timeout_seconds: 120, max_text_bytes: 100000, request_delay_ms: 0 };
    localTranslators = [...localTranslators, config];
    selectLocalTranslator(config.id);
  }

  async function persistProjectSettings() {
    if (!projectSummary) return;
    const settings: ProjectSettings = { schema_version: 1, reader_font_size_px: projectReaderFontSize, ai_prompts: aiPrompts, history_exit_policy: historyExitPolicy };
    await invoke('set_project_settings', { projectPath: projectSummary.path, settings });
  }

  async function loadProjectSettings() {
    if (!projectSummary) return;
    try {
      const settings = await invoke<ProjectSettings>('get_project_settings', { projectPath: projectSummary.path });
      projectReaderFontSize = settings.reader_font_size_px ?? null;
      aiPrompts = settings.ai_prompts ?? [];
      historyExitPolicy = settings.history_exit_policy ?? 'ask';
      if (aiPrompts.length) selectAiPrompt(aiPrompts[0].id);
      else { selectedAiPromptId = ''; aiPromptDraft = defaultAiPrompt(); }
    } catch {
      aiPrompts = [];
      projectReaderFontSize = null;
      historyExitPolicy = 'ask';
    }
  }

  function openAiSettings() {
    aiSettingsError = '';
    aiSettingsNotice = '';
    aiSettingsOpen = true;
    const providerId = aiProviders.some((provider) => provider.id === selectedAiProviderId) ? selectedAiProviderId : aiProviders[0]?.id;
    if (providerId) selectAiProvider(providerId);
    else { selectedAiProviderId = ''; aiDraft = defaultAiProvider('openai'); aiKeyStatus = 'missing'; }
    const promptId = aiPrompts.some((prompt) => prompt.id === selectedAiPromptId) ? selectedAiPromptId : aiPrompts[0]?.id;
    if (promptId) selectAiPrompt(promptId);
    else { selectedAiPromptId = ''; aiPromptDraft = defaultAiPrompt(); }
  }

  function changeAiKind(kind: AiProviderKind) {
    const previous = defaultAiProvider(aiDraft.kind);
    const next = defaultAiProvider(kind);
    aiDraft = {
      ...aiDraft,
      kind,
      base_url: !aiDraft.base_url.trim() || aiDraft.base_url === previous.base_url ? next.base_url : aiDraft.base_url,
      name: !aiDraft.name.trim() || aiDraft.name === previous.name ? next.name : aiDraft.name,
    };
    aiModels = [];
  }

  function selectAiProvider(id: string) {
    const provider = aiProviders.find((item) => item.id === id);
    if (!provider) return;
    selectedAiProviderId = id;
    aiDraft = { ...provider };
    aiApiKey = '';
    aiModels = [];
    aiSettingsError = '';
    void loadAiKeyStatus();
  }

  async function loadAiKeyStatus(configId = selectedAiProviderId || aiDraft.id) {
    if (!configId) { aiKeyStatus = 'missing'; return; }
    try { aiKeyStatus = await invoke<AiKeyStatus>('ai_key_status', { configId }); }
    catch { aiKeyStatus = 'missing'; }
  }

  function addAiProvider() {
    const provider = defaultAiProvider('openai');
    aiProviders = [...aiProviders, provider];
    selectAiProvider(provider.id);
  }

  async function saveAiProvider() {
    const base_url = aiDraft.base_url.trim();
    aiSettingsNotice = '';
    if (!isValidLibreTranslateUrl(base_url)) { aiSettingsError = t('aiErrorInvalidConfig'); return; }
    const name = aiDraft.name.trim() || aiProviderKindName(aiDraft.kind);
    const config: AiProviderConfig = {
      ...aiDraft,
      name,
      base_url,
      model: aiDraft.model.trim(),
      timeout_seconds: Math.max(1, Math.min(600, Number(aiDraft.timeout_seconds) || 120)),
    };
    aiProviders = aiProviders.some((item) => item.id === config.id)
      ? aiProviders.map((item) => item.id === config.id ? config : item)
      : [...aiProviders, config];
    selectedAiProviderId = config.id;
    aiDraft = { ...config };
    aiSettingsError = '';
    try { await persistAiSettings(); }
    catch (error) { aiSettingsError = aiErrorText(error); return; }
    if (aiApiKey.trim()) await saveAiKey();
    if (!aiSettingsError && !aiSettingsNotice) aiSettingsNotice = t('aiProviderSaved');
  }

  async function deleteAiProvider() {
    if (!aiDraft.id) return;
    const id = aiDraft.id;
    aiProviders = aiProviders.filter((item) => item.id !== id);
    if (aiProviders.length) selectAiProvider(aiProviders[0].id);
    else { selectedAiProviderId = ''; aiDraft = defaultAiProvider('openai'); aiKeyStatus = 'missing'; }
    try { await persistAiSettings(); }
    catch (error) { aiSettingsError = aiErrorText(error); return; }
    try { await invoke('ai_key_delete', { configId: id }); } catch { /* key may already be absent */ }
    aiSettingsNotice = t('aiProviderDeleted');
  }

  async function saveAiKey() {
    if (!aiDraft.id || !aiApiKey.trim()) return;
    aiSettingsError = '';
    try {
      const result = await invoke<AiKeySaveResult>('ai_key_set', { configId: aiDraft.id, key: aiApiKey.trim(), persist: aiKeyPersist });
      aiApiKey = '';
      await loadAiKeyStatus();
      if (!result.persisted && result.fallback_reason) aiSettingsNotice = t('aiKeyFallback');
      else aiSettingsNotice = t('aiKeySave');
    } catch (error) { aiSettingsError = aiErrorText(error); }
  }

  async function deleteAiKey() {
    if (!aiDraft.id) return;
    try { await invoke('ai_key_delete', { configId: aiDraft.id }); await loadAiKeyStatus(); }
    catch (error) { aiSettingsError = aiErrorText(error); }
  }

  async function testAiConnection() {
    aiTesting = true;
    aiSettingsError = '';
    aiSettingsNotice = '';
    try {
      const result = await invoke<AiConnectionResult>('ai_test_connection', { config: aiDraft, apiKey: aiApiKey.trim() });
      aiModels = result.models;
      if (result.models.length && !aiDraft.model.trim()) aiDraft = { ...aiDraft, model: result.models[0] };
      aiSettingsNotice = result.models_supported ? `${t('aiConnectionOk')} · ${result.models.join(', ')}` : `${t('aiConnectionOk')} · ${t('aiModelsUnsupported')}`;
    } catch (error) { aiSettingsError = aiErrorText(error); }
    finally { aiTesting = false; }
  }

  function selectAiPrompt(id: string) {
    const prompt = aiPrompts.find((item) => item.id === id);
    if (!prompt) return;
    selectedAiPromptId = id;
    aiPromptDraft = { ...prompt };
    aiPromptError = '';
    if (!prompt.include_context) aiIncludeContext = false;
  }

  function addAiPrompt() {
    const prompt = defaultAiPrompt();
    aiPrompts = [...aiPrompts, prompt];
    selectAiPrompt(prompt.id);
  }

  function aiPromptErrorText(error: unknown) {
    const text = String(error);
    const unknown = text.match(/^ai_prompt_unknown_variable:(.+)$/);
    if (unknown) return t('aiPromptUnknownVariable').replace('{name}', unknown[1]);
    if (text.includes('ai_prompt_missing_selected_text')) return t('aiPromptMissingSelectedText');
    return aiErrorText(error);
  }

  async function saveAiPrompt() {
    const prompt: AiPromptTemplate = {
      ...aiPromptDraft,
      name: aiPromptDraft.name.trim() || t('aiPromptTranslation'),
      instruction: aiPromptDraft.instruction.trim(),
    };
    aiPromptError = '';
    aiPromptNotice = '';
    try {
      await invoke('ai_validate_prompt', { prompt });
      aiPrompts = aiPrompts.some((item) => item.id === prompt.id)
        ? aiPrompts.map((item) => item.id === prompt.id ? prompt : item)
        : [...aiPrompts, prompt];
      selectedAiPromptId = prompt.id;
      aiPromptDraft = { ...prompt };
      await persistProjectSettings();
      aiPromptNotice = t('aiPromptSaved');
    } catch (error) { aiPromptError = aiPromptErrorText(error); }
  }

  async function deleteAiPrompt() {
    if (!aiPromptDraft.id) return;
    aiPromptError = '';
    aiPrompts = aiPrompts.filter((item) => item.id !== aiPromptDraft.id);
    if (aiPrompts.length) selectAiPrompt(aiPrompts[0].id);
    else { selectedAiPromptId = ''; aiPromptDraft = defaultAiPrompt(); }
    try {
      await persistProjectSettings();
      aiPromptNotice = t('aiPromptDeleted');
    } catch (error) { aiPromptError = aiErrorText(error); }
  }

  function openAiTranslation(promptId?: string) {
    if (!selectedText.trim()) return;
    openTranslation('selection');
    translationProvider = 'ai';
    aiIncludeContext = false;
    translationResult = '';
    const prompt = promptId ? aiPrompts.find((item) => item.id === promptId) : undefined;
    selectedAiPromptId = prompt?.id ?? aiPrompts.find((item) => item.category === 'translation')?.id ?? '';
    if (!activeAiProvider() && aiProviders.length) selectedAiProviderId = aiProviders[0].id;
    void loadAiKeyStatus(activeAiProvider()?.id ?? '');
    translationOpen = true;
  }

  function openAiTranslationFromMenu(promptId?: string) {
    if (aiContextMenu) {
      selectedText = aiContextMenu.text;
      selectedPreviousParagraph = aiContextMenu.previous;
      selectedNextParagraph = aiContextMenu.next;
    }
    aiContextMenu = null;
    openAiTranslation(promptId);
  }

  async function startAiTranslation() {
    const provider = activeAiProvider();
    const prompt = activeAiPrompt();
    if (!projectSummary || !provider || !prompt || !selectedText.trim()) return;
    translationError = '';
    translationNotice = '';
    translationResult = '';
    translationBusy = true;
    aiTaskId = `ai-${Date.now()}-${Math.random().toString(16).slice(2)}`;
    try {
      await invoke('start_ai_translation', {
        projectPath: projectSummary.path,
        taskId: aiTaskId,
        options: {
          configId: provider.id,
          promptId: prompt.id,
          sourceLanguage: translationSourceLanguage,
          targetLanguage: translationTargetLanguage,
          text: selectedText,
          includeContext: aiIncludeContext,
          previousParagraph: aiIncludeContext ? selectedPreviousParagraph : '',
          nextParagraph: aiIncludeContext ? selectedNextParagraph : '',
          force: translationForce,
        },
      });
    } catch (error) { translationBusy = false; translationError = aiErrorText(error); }
  }

  function ensureProofreadingPrompt(): AiPromptTemplate | undefined {
    const existing = aiPrompts.find((prompt) => prompt.category === 'proofreading');
    if (existing) return existing;
    const prompt = defaultProofreadingPrompt();
    aiPrompts = [...aiPrompts, prompt];
    selectedAiPromptId = prompt.id;
    aiPromptDraft = { ...prompt };
    void persistProjectSettings().catch((error) => { aiPromptError = aiErrorText(error); });
    return prompt;
  }

  function openProofreading() {
    const view = activeEditorView;
    if (!view || !selectedRange || !selectedText.trim()) return;
    if (!view.contentDOM.isContentEditable) { documentStatus = t('documentReadOnly'); return; }
    const prompt = ensureProofreadingPrompt();
    if (!prompt) return;
    proofreadingOriginal = selectedText;
    proofreadingFrom = selectedRange.from;
    proofreadingTo = selectedRange.to;
    proofreadingDocLength = view.state.doc.length;
    proofreadingPath = activeEditorPath || selectedDocumentPath;
    proofreadingPromptId = prompt.id;
    proofreadingScope = { punctuation: true, spelling: true, grammar: true, comprehensive: true };
    proofreadingResult = '';
    proofreadingChanges = [];
    proofreadingSelectedIds = [];
    proofreadingError = '';
    proofreadingNotice = '';
    proofreadingBusy = false;
    proofreadingTaskId = '';
    proofreadingOpen = true;
  }

  function openProofreadingFromMenu() {
    if (aiContextMenu) {
      selectedText = aiContextMenu.text;
      selectedPreviousParagraph = aiContextMenu.previous;
      selectedNextParagraph = aiContextMenu.next;
      selectedRange = activeEditorView ? { from: activeEditorView.state.selection.main.from, to: activeEditorView.state.selection.main.to } : selectedRange;
    }
    aiContextMenu = null;
    openProofreading();
  }

  function proofreadingScopeValues() {
    return (['punctuation', 'spelling', 'grammar', 'comprehensive'] as const).filter((key) => proofreadingScope[key]);
  }

  async function startProofreading() {
    const provider = activeAiProvider();
    const prompt = aiPrompts.find((item) => item.id === proofreadingPromptId);
    if (!projectSummary || !provider || !prompt) {
      proofreadingError = !provider ? t('proofreadingNoProvider') : t('proofreadingNoPrompt');
      return;
    }
    proofreadingError = '';
    proofreadingNotice = '';
    proofreadingResult = '';
    proofreadingChanges = [];
    proofreadingSelectedIds = [];
    proofreadingBusy = true;
    proofreadingTaskId = `proofreading-${Date.now()}-${Math.random().toString(16).slice(2)}`;
    try {
      await invoke('start_ai_proofreading', {
        projectPath: projectSummary.path,
        taskId: proofreadingTaskId,
        options: {
          configId: provider.id,
          promptId: prompt.id,
          sourceLanguage: translationSourceLanguage,
          targetLanguage: translationTargetLanguage,
          text: proofreadingOriginal,
          includeContext: false,
          previousParagraph: '',
          nextParagraph: '',
          force: false,
          scope: proofreadingScopeValues(),
        },
      });
    } catch (error) {
      proofreadingBusy = false;
      proofreadingError = aiErrorText(error);
    }
  }

  async function buildProofreadingDiff() {
    if (!proofreadingResult.trim()) {
      proofreadingNotice = t('proofreadingNoChanges');
      return;
    }
    try {
      const changes = await invoke<TextChange[]>('diff_text', { original: proofreadingOriginal, revised: proofreadingResult });
      proofreadingChanges = changes;
      proofreadingSelectedIds = changes.map((change) => change.id);
      proofreadingNotice = changes.length ? '' : t('proofreadingNoChanges');
    } catch (error) {
      proofreadingError = String(error).includes('diff_too_many') ? t('proofreadingTooManyChanges') : t('proofreadingDiffError');
    }
  }

  function toggleProofreadingChange(id: number, checked: boolean) {
    proofreadingSelectedIds = checked
      ? [...new Set([...proofreadingSelectedIds, id])]
      : proofreadingSelectedIds.filter((selected) => selected !== id);
  }

  function selectAllProofreading() {
    proofreadingSelectedIds = proofreadingChanges.map((change) => change.id);
  }

  function rejectAllProofreading() {
    proofreadingOpen = false;
    proofreadingBusy = false;
  }

  async function cancelProofreading() {
    if (!proofreadingTaskId) return;
    try { await invoke('cancel_ai_translation', { taskId: proofreadingTaskId }); }
    catch (error) { proofreadingError = aiErrorText(error); }
    proofreadingBusy = false;
    proofreadingTaskId = '';
  }

  function applyProofreading() {
    const view = activeEditorView;
    if (!view || !view.dom.isConnected || activeEditorPath !== proofreadingPath) {
      proofreadingError = t('proofreadingConflict');
      return;
    }
    if (view.state.doc.length !== proofreadingDocLength || view.state.doc.sliceString(proofreadingFrom, proofreadingTo) !== proofreadingOriginal) {
      proofreadingError = t('proofreadingConflict');
      return;
    }
    const selected = proofreadingChanges
      .filter((change) => proofreadingSelectedIds.includes(change.id))
      .sort((left, right) => left.old_start - right.old_start);
    if (!selected.length) {
      proofreadingNotice = t('proofreadingNoChanges');
      return;
    }
    view.dispatch({
      changes: selected.map((change) => ({
        from: proofreadingFrom + change.old_start,
        to: proofreadingFrom + change.old_end,
        insert: change.new_text,
      })),
      userEvent: 'input.ai-proofreading',
    });
    proofreadingOpen = false;
    proofreadingBusy = false;
    documentStatus = t('proofreadingApplied');
  }

  function isTextPath(path: string) {
    return /\.(md|markdown|txt)$/i.test(path);
  }

  function isHistoryPath(path: string) {
    return path.startsWith('translations/') && isTextPath(path);
  }

  function historyErrorText(error: unknown) {
    const code = String(error).split(':')[0];
    if (code === 'history_empty_diff') return t('historyEmptyDiff');
    if (code === 'history_conflict') return t('historyConflict');
    if (code === 'history_invalid_document' || code === 'history_text_required') return t('historyTranslationsOnly');
    if (code === 'history_link_self') return t('historyLinkSelf');
    if (code === 'history_link_exists') return t('historyLinkExists');
    if (code === 'history_chain_corrupt' || code === 'history_invalid_version') return t('historyChainError');
    return t('historyError');
  }

  function historyDate(value: number) {
    return new Date(value).toLocaleString(locale === 'ru' ? 'ru-RU' : 'en-US');
  }

  function selectedHistoryVersion() {
    return historyVersions.find((version) => version.id === historySelectedVersionId);
  }

  async function loadHistoryVersions() {
    if (!projectSummary || !historyPath) return;
    try {
      historyVersions = await invoke<VersionSummary[]>('history_list_versions', { projectPath: projectSummary.path, relativePath: historyPath });
      if (!historyVersions.some((version) => version.id === historySelectedVersionId)) {
        historySelectedVersionId = historyVersions[0]?.id ?? '';
      }
    } catch (error) {
      historyError = historyErrorText(error);
    }
  }

  function openHistory() {
    const path = activeEditorPath || selectedDocumentPath;
    if (!isHistoryPath(path)) { documentStatus = t('historyTranslationsOnly'); return; }
    historyPath = path;
    historyOpen = true;
    historySelectedVersionId = '';
    historyComment = '';
    historyError = '';
    historyNotice = '';
    historyLimitWarning = false;
    pendingHistoryRestore = null;
    void loadHistoryVersions();
  }

  async function createHistoryVersion(pruneOldest = false) {
    if (!projectSummary || !historyPath) return;
    historyBusy = true;
    historyError = '';
    historyNotice = '';
    try {
      const panel = findDocumentPanel(historyPath);
      await panel?.flushSave();
      if (panel?.hasUnsavedChanges()) { historyError = t('historyUnsaved'); return; }
      await invoke('history_create_version', { projectPath: projectSummary.path, relativePath: historyPath, comment: historyComment, pruneOldest });
      historyComment = '';
      historyLimitWarning = false;
      pendingHistoryRestore = null;
      historyNotice = pruneOldest ? t('historyVersionCreatedPruned') : t('historyVersionCreated');
      await loadHistoryVersions();
    } catch (error) {
      if (!pruneOldest && String(error).includes('history_version_limit')) {
        historyLimitWarning = true;
        pendingHistoryRestore = null;
      } else {
        historyError = historyErrorText(error);
      }
    }
    finally { historyBusy = false; }
  }

  async function confirmHistoryLimit() {
    if (pendingHistoryRestore) {
      const version = pendingHistoryRestore;
      pendingHistoryRestore = null;
      historyLimitWarning = false;
      await restoreHistoryVersion(version, true);
    } else {
      await createHistoryVersion(true);
    }
  }

  function cancelHistoryLimit() {
    historyLimitWarning = false;
    pendingHistoryRestore = null;
  }

  function refreshDocumentPanel(path: string) {
    for (const panel of documentPanels) {
      if (panel.panelPath() === path) void panel.refreshFromDisk();
    }
  }

  async function restoreHistoryVersion(version: VersionSummary, confirmed = false) {
    if (!projectSummary || !historyPath) return;
    if (!confirmed && historyVersions.length >= 50) {
      pendingHistoryRestore = version;
      historyLimitWarning = true;
      return;
    }
    historyBusy = true;
    historyError = '';
    historyNotice = '';
    try {
      const panel = findDocumentPanel(historyPath);
      await panel?.flushSave();
      if (panel?.hasUnsavedChanges()) { historyError = t('historyUnsaved'); return; }
      const result = await invoke<RestoreResult>('history_restore_version', { projectPath: projectSummary.path, relativePath: historyPath, versionId: version.id });
      historyNotice = result.changed ? t('historyRestored') : t('historyAlreadyCurrent');
      historyLimitWarning = false;
      pendingHistoryRestore = null;
      refreshDocumentPanel(historyPath);
      await loadHistoryVersions();
    } catch (error) { historyError = historyErrorText(error); }
    finally { historyBusy = false; }
  }

  function findDocumentPanel(path: string) {
    for (const panel of documentPanels) {
      if (panel.panelPath() === path) return panel;
    }
    return undefined;
  }

  function clearAllLinkHighlights() {
    for (const panel of documentPanels) panel.clearLinkHighlight();
  }

  async function loadAllLinks() {
    if (!projectSummary) return;
    try {
      const all = await invoke<DocumentLink[]>('history_all_links', { projectPath: projectSummary.path });
      linkedPaths.clear();
      for (const link of all) {
        linkedPaths.add(link.source_path);
        linkedPaths.add(link.target_path);
      }
    } catch { linkedPaths.clear(); }
  }

  function scheduleLinkHighlight(path: string, position: number) {
    if (!projectSummary || !path || !linkedPaths.has(path)) { clearAllLinkHighlights(); return; }
    const key = `${path}:${position}`;
    if (key === lastLinkKey) return;
    lastLinkKey = key;
    if (linkHoverTimer) clearTimeout(linkHoverTimer);
    linkHoverTimer = setTimeout(() => {
      void invoke<LinkTarget | null>('history_link_target', { projectPath: projectSummary!.path, relativePath: path, position }).then((target) => {
        clearAllLinkHighlights();
        if (!target) return;
        findDocumentPanel(target.target_path)?.highlightLink(target.target_start, target.target_end);
      }).catch(() => clearAllLinkHighlights());
    }, 140);
  }

  function openLinkDialog() {
    const path = activeEditorPath || selectedDocumentPath;
    if (!projectSummary || !isTextPath(path)) { documentStatus = t('historyTextOnly'); return; }
    linkPath = path;
    linkTargetPath = '';
    linkDialogOpen = true;
    linkError = '';
    linkNotice = '';
    selectedLinkId = '';
    linkBlocks = [];
    void loadLinks();
  }

  async function loadLinks() {
    if (!projectSummary || !linkPath) return;
    try {
      links = await invoke<DocumentLink[]>('history_document_links', { projectPath: projectSummary.path, relativePath: linkPath });
      if (!links.some((link) => link.id === selectedLinkId)) selectedLinkId = links[0]?.id ?? '';
      linkCandidates = entries
        .filter((entry) => !entry.directory && isTextPath(entry.relative_path) && entry.relative_path !== linkPath)
        .map((entry) => entry.relative_path);
      if (selectedLinkId) await loadLinkBlocks();
      else linkBlocks = [];
    } catch (error) { linkError = historyErrorText(error); }
  }

  async function createLink() {
    if (!projectSummary || !linkPath || !linkTargetPath) return;
    linkBusy = true;
    linkError = '';
    try {
      const link = await invoke<DocumentLink>('history_create_link', { projectPath: projectSummary.path, sourcePath: linkPath, targetPath: linkTargetPath });
      selectedLinkId = link.id;
      linkTargetPath = '';
      linkNotice = t('linkCreated');
      await loadAllLinks();
      await loadLinks();
    } catch (error) { linkError = historyErrorText(error); }
    finally { linkBusy = false; }
  }

  async function deleteLink(link: DocumentLink) {
    if (!projectSummary) return;
    try {
      await invoke('history_delete_link', { projectPath: projectSummary.path, linkId: link.id });
      if (selectedLinkId === link.id) selectedLinkId = '';
      await loadAllLinks();
      await loadLinks();
    } catch (error) { linkError = historyErrorText(error); }
  }

  async function selectLink(link: DocumentLink) {
    selectedLinkId = link.id;
    await loadLinkBlocks();
  }

  async function loadLinkBlocks() {
    if (!projectSummary || !selectedLinkId) { linkBlocks = []; return; }
    try { linkBlocks = await invoke<BlockLink[]>('history_block_links', { projectPath: projectSummary.path, linkId: selectedLinkId }); }
    catch (error) { linkError = historyErrorText(error); }
  }

  async function correctBlock(block: BlockLink) {
    if (!projectSummary) return;
    const link = links.find((item) => item.id === selectedLinkId);
    if (!link) return;
    if (activeEditorPath !== link.target_path || !selectedRange) {
      linkError = t('linkSelectTarget');
      return;
    }
    try {
      await invoke('history_update_block_link', {
        projectPath: projectSummary.path,
        blockId: block.id,
        targetStart: selectedRange.from,
        targetEnd: selectedRange.to,
      });
      linkNotice = t('linkBlockUpdated');
      await loadLinkBlocks();
    } catch (error) { linkError = historyErrorText(error); }
  }

  async function handleWindowClose(appWindow: ReturnType<typeof getCurrentWindow>) {
    if (closeHandled) return;
    closeHandled = true;
    if (!projectSummary) { allowWindowClose = true; await appWindow.close(); return; }
    await Promise.all([...documentPanels].map((panel) => panel.flushSave().catch(() => undefined)));
    if ([...documentPanels].some((panel) => panel.hasUnsavedChanges())) {
      historyExitPending = [];
      historyExitError = t('historyUnsaved');
      historyExitOpen = true;
      return;
    }
    if (historyExitPolicy === 'never') { allowWindowClose = true; await appWindow.close(); return; }
    try {
      const pending = await invoke<PendingHistoryDocument[]>('history_pending_documents', { projectPath: projectSummary.path });
      if (!pending.length) { allowWindowClose = true; await appWindow.close(); return; }
      historyExitPending = pending;
      historyExitComment = '';
      historyExitRemember = false;
      historyExitError = '';
      if (historyExitPolicy === 'always' && !pending.some((item) => item.at_limit)) {
        try {
          await invoke('history_create_versions', { projectPath: projectSummary.path, relativePaths: pending.map((item) => item.relative_path), comment: '', pruneOldest: false });
          allowWindowClose = true;
          await appWindow.close();
        } catch (error) {
          historyExitError = historyErrorText(error);
          historyExitOpen = true;
        }
        return;
      }
      historyExitOpen = true;
    } catch (error) {
      historyExitPending = [];
      historyExitError = historyErrorText(error);
      historyExitOpen = true;
    }
  }

  async function rememberExitPolicy(policy: HistoryExitPolicy) {
    historyExitPolicy = policy;
    try { await persistProjectSettings(); }
    catch (error) { historyExitError = historyErrorText(error); throw error; }
  }

  async function exitWithoutHistory() {
    if (!projectSummary) return;
    historyExitBusy = true;
    try {
      if (historyExitRemember) await rememberExitPolicy('never');
      allowWindowClose = true;
      await getCurrentWindow().close();
    } catch { /* keep the window open */ }
    finally { historyExitBusy = false; }
  }

  async function createHistoryAndExit() {
    if (!projectSummary) return;
    historyExitBusy = true;
    historyExitError = '';
    try {
      await invoke('history_create_versions', {
        projectPath: projectSummary.path,
        relativePaths: historyExitPending.map((item) => item.relative_path),
        comment: historyExitComment,
        pruneOldest: historyExitPending.some((item) => item.at_limit),
      });
      if (historyExitRemember) await rememberExitPolicy('always');
      allowWindowClose = true;
      await getCurrentWindow().close();
    } catch (error) {
      historyExitError = historyErrorText(error);
    } finally { historyExitBusy = false; }
  }

  function cancelHistoryExit() {
    closeHandled = false;
    historyExitOpen = false;
    historyExitBusy = false;
    historyExitError = '';
  }

  async function loadSettings() {
    try {
      const settings = await invoke<GlobalSettings>('get_global_settings');
      locale = settings.locale;
      themeMode = settings.theme;
      recentProjects = settings.recent_projects.map(String);
      if (Array.isArray(settings.local_translators) && settings.local_translators.length) {
        localTranslators = settings.local_translators;
        selectLocalTranslator(settings.local_translators[0].id);
      }
      if (Array.isArray(settings.ai_providers)) {
        aiProviders = settings.ai_providers;
        if (aiProviders.length) selectedAiProviderId = aiProviders[0].id;
      }
      if (typeof settings.libretranslate_url === 'string' && isValidLibreTranslateUrl(settings.libretranslate_url)) {
        libreTranslateUrl = settings.libretranslate_url;
        persistedLibreTranslateUrl = settings.libretranslate_url;
      }
    } catch {
      try {
        const settings = JSON.parse(localStorage.getItem('tworkspace-global-settings') ?? '{}') as Partial<GlobalSettings>;
        if (settings.locale === 'ru' || settings.locale === 'en') locale = settings.locale;
        if (settings.theme === 'system' || settings.theme === 'light' || settings.theme === 'dark') themeMode = settings.theme;
        if (Array.isArray(settings.recent_projects)) recentProjects = settings.recent_projects.map(String).slice(0, 10);
        if (Array.isArray(settings.local_translators) && settings.local_translators.length) {
          localTranslators = settings.local_translators;
          selectLocalTranslator(settings.local_translators[0].id);
        }
        if (Array.isArray(settings.ai_providers)) {
          aiProviders = settings.ai_providers;
          if (aiProviders.length) selectedAiProviderId = aiProviders[0].id;
        }
        if (typeof settings.libretranslate_url === 'string' && isValidLibreTranslateUrl(settings.libretranslate_url)) {
          libreTranslateUrl = settings.libretranslate_url;
          persistedLibreTranslateUrl = settings.libretranslate_url;
        }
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

  async function refreshDictionary() {
    if (!projectSummary) return;
    if (dictionaryScope === 'all') {
      globalDictionaryEntries = await invoke<GlobalDictionaryEntry[]>('search_all_project_dictionaries', { query: dictionaryQuery, sourceLanguage: dictionarySourceFilter || null, targetLanguage: dictionaryTargetFilter || null, tag: dictionaryTagFilter || null });
      await refreshDictionaryHighlights();
      return;
    }
    dictionaryEntries = await invoke<DictionaryEntry[]>('list_dictionary_entries', { projectPath: projectSummary.path, query: dictionaryQuery, sourceLanguage: dictionarySourceFilter || null, targetLanguage: dictionaryTargetFilter || null, tag: dictionaryTagFilter || null });
    await refreshDictionaryHighlights();
  }

  async function refreshDictionaryHighlights() {
    if (!projectSummary) return;
    const projectPath = projectSummary.path;
    const [allEntries, allTags, enabledTags] = await Promise.all([
      invoke<DictionaryEntry[]>('list_dictionary_entries', { projectPath, query: '', sourceLanguage: null, targetLanguage: null, tag: null }),
      invoke<string[]>('list_dictionary_tags', { projectPath }),
      invoke<string[]>('get_dictionary_highlight_tags', { projectPath }),
    ]);
    dictionaryHighlightEntries = allEntries;
    dictionaryAvailableTags = [...new Set(['name', ...allTags])];
    dictionaryHighlightTags = enabledTags;
    dictionaryHighlightRevision++;
    for (const editor of dictionaryEditors) editor.dispatch({ effects: dictionaryHighlightEffect.of(dictionaryHighlightRevision) });
  }

  async function toggleDictionaryHighlightTag(tag: string, enabled: boolean) {
    if (!projectSummary) return;
    const tags = enabled ? [...new Set([...dictionaryHighlightTags, tag])] : dictionaryHighlightTags.filter((item) => item !== tag);
    try {
      dictionaryHighlightTags = await invoke<string[]>('set_dictionary_highlight_tags', { projectPath: projectSummary.path, tags });
      dictionaryHighlightRevision++;
      for (const editor of dictionaryEditors) editor.dispatch({ effects: dictionaryHighlightEffect.of(dictionaryHighlightRevision) });
    } catch { dictionaryError = t('dictionaryError'); }
  }

  async function openDictionary(expression = '') {
    dictionaryDraft = emptyDictionaryEntry(expression);
    if (expression && selectedDocumentPath) {
      dictionaryDraft.source_document = selectedDocumentPath;
      dictionaryDraft.source_chapter = selectedDocumentPath.split('/').pop() ?? '';
    }
    dictionaryDraftProjectPath = projectSummary?.path ?? '';
    dictionaryError = '';
    dictionaryNotice = '';
    dictionaryImportIssues = [];
    dictionaryOpen = true;
    try { await refreshDictionary(); } catch { dictionaryError = t('dictionaryError'); }
  }

  async function saveDictionaryEntry() {
    if (!projectSummary || dictionaryBusy) return;
    dictionaryBusy = true; dictionaryError = '';
    const entry = { ...dictionaryDraft, additional_values: dictionaryDraft.additional_values.map((x) => x.trim()).filter(Boolean), tags: dictionaryDraft.tags.map((x) => x.trim()).filter(Boolean) };
    try {
      const targetProjectPath = dictionaryDraftProjectPath || projectSummary.path;
      if (entry.id === null) await invoke('add_dictionary_entry', { projectPath: targetProjectPath, entry });
      else await invoke('update_dictionary_entry', { projectPath: targetProjectPath, entry });
      dictionaryDraft = emptyDictionaryEntry();
      dictionaryDraftProjectPath = projectSummary.path;
      await refreshDictionary();
    } catch (error) {
      const duplicate = String(error).match(/^duplicate:(\d+)$/);
      if (duplicate && projectSummary) {
        const existing = await invoke<DictionaryEntry[]>('list_dictionary_entries', { projectPath: projectSummary.path, query: '', sourceLanguage: null, targetLanguage: null, tag: null });
        const found = existing.find((item) => item.id === Number(duplicate[1]));
        if (found) { dictionaryDraft = { ...found }; dictionaryDraftProjectPath = projectSummary.path; dictionaryNotice = t('dictionaryAugmentPrompt'); }
        dictionaryError = t('dictionaryDuplicate');
      } else dictionaryError = t('dictionaryError');
    } finally { dictionaryBusy = false; }
  }

  async function importDictionary() {
    if (!projectSummary || dictionaryBusy) return;
    const source = await openNativeDialog({ multiple: false, filters: [{ name: t('dictionaryFiles'), extensions: ['csv', 'json'] }], title: t('dictionaryImport') });
    if (!source || Array.isArray(source)) return;
    const format = source.toLowerCase().endsWith('.csv') ? 'csv' : 'json';
    dictionaryBusy = true; dictionaryError = '';
    try {
      const report = await invoke<DictionaryImportReport>('import_dictionary_file', { projectPath: projectSummary.path, sourcePath: source, format });
      dictionaryImportIssues = report.issues;
      dictionaryNotice = t('dictionaryImportSummary').replace('{count}', String(report.imported)).replace('{duplicates}', String(report.duplicates)).replace('{errors}', String(report.issues.length));
      await refreshDictionary();
    } catch { dictionaryError = t('dictionaryImportError'); }
    finally { dictionaryBusy = false; }
  }

  async function exportDictionary(format: 'csv' | 'json') {
    if (!projectSummary || dictionaryBusy) return;
    const relativePath = `exports/dictionary.${format}`;
    dictionaryBusy = true; dictionaryError = '';
    try {
      await invoke('save_dictionary_export', { projectPath: projectSummary.path, relativePath, format, overwrite: false });
      await refreshProjectTree();
      dictionaryNotice = t('dictionaryExported');
    } catch (error) {
      if (String(error) === 'export_destination_exists' && window.confirm(t('dictionaryOverwritePrompt'))) {
        try { await invoke('save_dictionary_export', { projectPath: projectSummary.path, relativePath, format, overwrite: true }); await refreshProjectTree(); dictionaryNotice = t('dictionaryExported'); }
        catch { dictionaryError = t('dictionaryError'); }
      } else dictionaryError = t('dictionaryError');
    } finally { dictionaryBusy = false; }
  }

  async function removeDictionaryEntry(row: GlobalDictionaryEntry) {
    if (row.entry.id === null || !window.confirm(t('dictionaryDeletePrompt'))) return;
    try { await invoke('delete_dictionary_entry', { projectPath: row.project_path, id: row.entry.id }); await refreshDictionary(); }
    catch { dictionaryError = t('dictionaryError'); }
  }

  function editDictionaryEntry(row: GlobalDictionaryEntry) { dictionaryDraft = { ...row.entry }; dictionaryDraftProjectPath = row.project_path; }
  async function augmentDictionaryEntry(id: number) {
    if (!projectSummary) return;
    const existing = await invoke<DictionaryEntry[]>('list_dictionary_entries', { projectPath: projectSummary.path, query: '', sourceLanguage: null, targetLanguage: null, tag: null });
    const found = existing.find((entry) => entry.id === id);
    if (found) { dictionaryDraft = { ...found }; dictionaryDraftProjectPath = projectSummary.path; dictionaryNotice = t('dictionaryAugmentPrompt'); }
  }
  function clearDictionaryForm() { dictionaryDraft = emptyDictionaryEntry(); dictionaryDraftProjectPath = projectSummary?.path ?? ''; }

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
    await loadProjectSettings();
    await loadAllLinks();
    await refreshProjectTree();
    await refreshDictionaryHighlights().catch(() => { dictionaryHighlightEntries = []; });
    const session = await invoke<WorkspaceSession>('get_workspace_session', { projectPath: summary.path }).catch(() => null);
    const serializedPanelsValue = session?.layout?.panels;
    const serializedPanels = serializedPanelsValue && typeof serializedPanelsValue === 'object' && !Array.isArray(serializedPanelsValue)
      ? serializedPanelsValue as Record<string, { title?: string; component?: string; params?: Record<string, unknown> }>
      : {};
    await tick();
    dockviewApi?.dispose();
    dockviewApi = createDockview(dockHost!, { theme: dockviewTheme(), createComponent: () => new DocumentPanel() });
    if (session?.layout) {
      try { dockviewApi.fromJSON(session.layout); }
      catch { dockviewApi.clear(); }
    }
    for (const [id, savedPanel] of Object.entries(serializedPanels)) {
      const existingPanel = dockviewApi.panels.find((panel) => panel.id === id);
      if (!existingPanel) {
        dockviewApi.addPanel({
          id,
          title: savedPanel.title ?? String(savedPanel.params?.relativePath ?? t('newDocumentTab')),
          component: 'document',
          params: savedPanel.params ?? {},
        });
        continue;
      }
      const savedPath = savedPanel.params?.relativePath;
      const currentParams = existingPanel.api.getParameters();
      if (typeof savedPath === 'string' && typeof currentParams.relativePath !== 'string') {
        existingPanel.api.updateParameters({ ...savedPanel.params, ...currentParams, relativePath: savedPath });
      }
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
    let disposed = false;
    let unlistenClose: UnlistenFn | undefined;
    if ('__TAURI_INTERNALS__' in window) {
      const appWindow = getCurrentWindow();
      void appWindow.onCloseRequested((event) => {
        if (allowWindowClose || !projectSummary) return;
        event.preventDefault();
        void handleWindowClose(appWindow);
      }).then((unlisten) => { if (disposed) unlisten(); else unlistenClose = unlisten; }).catch(() => undefined);
    }
    void listen<TranslationEvent>('translation-task', (event) => {
      const payload = event.payload;
      if (payload.task_id === translationTaskId) {
        if (payload.translated_text !== null) translationResult = payload.translated_text;
        if (payload.status === 'complete' || payload.status === 'failed') {
          translationBusy = false;
          if (payload.error_code) translationError = translationErrorText(payload.error_code);
          if (payload.retry_after_seconds !== null) translationError = t('translationRetryAfter').replace('{seconds}', String(payload.retry_after_seconds));
        }
      }
      if (payload.job_id && payload.job_id === activeTranslationJob) {
        if (payload.completed_blocks !== null && payload.total_blocks !== null) translationNotice = t('translationProgress').replace('{completed}', String(payload.completed_blocks)).replace('{total}', String(payload.total_blocks));
        if (payload.status === 'completed' || payload.status === 'partial' || payload.status === 'quota_paused' || payload.status === 'source_changed') {
          translationBusy = false;
          if (payload.error_code) translationError = translationErrorText(payload.error_code);
          if (payload.retry_after_seconds !== null) translationError = t('translationRetryAfter').replace('{seconds}', String(payload.retry_after_seconds));
          if (payload.output_path) translationNotice = `${translationNotice} · ${payload.output_path}`;
          void refreshProjectTree();
        }
        void refreshTranslationJobs();
      }
    }).then((unlisten) => { if (disposed) unlisten(); else unlistenTranslation = unlisten; }).catch(() => undefined);
    void listen<AiEvent>('ai-task', (event) => {
      const payload = event.payload;
      if (payload.task_id === proofreadingTaskId) {
        if (payload.status === 'chunk' && payload.delta) proofreadingResult += payload.delta;
        if (payload.status === 'complete') {
          proofreadingBusy = false;
          if (payload.text !== null) proofreadingResult = payload.text;
          proofreadingTaskId = '';
          void buildProofreadingDiff();
        }
        if (payload.status === 'failed') {
          proofreadingBusy = false;
          proofreadingError = payload.error_code ? aiErrorText(payload.error_code) : t('aiErrorGeneric');
          if (payload.retry_after_seconds !== null) proofreadingError = t('translationRetryAfter').replace('{seconds}', String(payload.retry_after_seconds));
          proofreadingTaskId = '';
        }
        return;
      }
      if (payload.task_id !== aiTaskId) return;
      if (payload.status === 'chunk' && payload.delta) {
        translationResult += payload.delta;
      }
      if (payload.status === 'complete') {
        translationBusy = false;
        if (payload.text !== null) translationResult = payload.text;
        translationNotice = payload.cached ? t('aiCached') : '';
        aiTaskId = '';
      }
      if (payload.status === 'failed') {
        translationBusy = false;
        translationError = payload.error_code ? aiErrorText(payload.error_code) : t('aiErrorGeneric');
        if (payload.retry_after_seconds !== null) translationError = t('translationRetryAfter').replace('{seconds}', String(payload.retry_after_seconds));
        aiTaskId = '';
      }
    }).then((unlisten) => { if (disposed) unlisten(); else unlistenAi = unlisten; }).catch(() => undefined);
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    const onThemeChange = () => { if (themeMode === 'system') applyTheme(); };
    media.addEventListener('change', onThemeChange);
    return () => {
      disposed = true;
      unlistenTranslation?.();
      unlistenAi?.();
      unlistenClose?.();
      if (linkHoverTimer) clearTimeout(linkHoverTimer);
      media.removeEventListener('change', onThemeChange);
      if (treeRefreshTimer) clearInterval(treeRefreshTimer);
      if (sessionSaveTimer) clearTimeout(sessionSaveTimer);
      dockviewApi?.dispose();
      dockviewApi = undefined;
    };
  });
</script>

<svelte:head><title>T Workspace</title></svelte:head>
<svelte:window onclick={() => aiContextMenu = null} onkeydown={(event) => { if (event.key === 'Escape') aiContextMenu = null; }} />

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
        <div class="rail-actions"><button class="toolbar-action" onclick={() => void openDictionary()}>{t('dictionaryTitle')}</button><button class="toolbar-action" onclick={importDocuments}>{t('importDocuments')}</button><button class="toolbar-action" onclick={openExportDialog}>{t('assembleExport')}</button><button class="toolbar-action" onclick={createMarkdown}>{t('newMarkdown')}</button></div>
        <div class="rail-footer"><span class="status-dot"></span> {t('localPrototype')}</div>
      </aside>
      <section class="work-area" aria-label={t('workspace')}>
        <div class="work-toolbar"><div><span class="toolbar-caption">{t('workspace')}</span><span class="toolbar-separator">/</span><span>{projectSummary.manifest.name}</span></div><button class="toolbar-action" onclick={() => void openDictionary(selectedText)}>{t('dictionaryAddSelection')}</button><button class="toolbar-action" onclick={() => openTranslation('selection')} disabled={!selectedText.trim()}>{t('translateSelection')}</button><button class="toolbar-action" onclick={() => openAiTranslation()} disabled={!selectedText.trim() || !aiProviders.length}>{t('aiTranslate')}</button><button class="toolbar-action" onclick={openProofreading} disabled={!selectedText.trim() || !aiProviders.length}>{t('aiProofreading')}</button><button class="toolbar-action" onclick={openAiSettings}>{t('aiOpenSettings')}</button><button class="toolbar-action" onclick={openHistory} disabled={!isHistoryPath(activeEditorPath || selectedDocumentPath)}>{t('historyButton')}</button><button class="toolbar-action" onclick={openLinkDialog} disabled={!isTextPath(activeEditorPath || selectedDocumentPath)}>{t('linkButton')}</button><button class="toolbar-action" onclick={() => openTranslation('document')} disabled={!/\.(md|markdown|txt)$/i.test(selectedDocumentPath)}>{t('translateDocument')}</button><button class="toolbar-action" onclick={createMarkdown}>{t('newMarkdown')}</button><button class="toolbar-action" onclick={() => addPanel(undefined, 'read')}>{t('newDocumentTab')}</button></div>
        <div class="dock-host" bind:this={dockHost}></div>
        <footer class="statusbar"><span class="saved-indicator"><span class="status-dot"></span>{documentStatus || t('sessionAutosaved')}</span><span>{t('stage')}</span></footer>
      </section>
    </main>
  {/if}
  {#if dictionaryOpen}
    <div class="modal-backdrop">
      <dialog open class="dictionary-dialog" aria-labelledby="dictionary-title">
        <div class="dictionary-heading"><h2 id="dictionary-title">{t('dictionaryTitle')}</h2><button class="toolbar-action" onclick={() => dictionaryOpen = false}>{t('cancel')}</button></div>
        <div class="dictionary-toolbar"><input type="search" bind:value={dictionaryQuery} oninput={() => void refreshDictionary()} placeholder={t('dictionarySearch')} aria-label={t('dictionarySearch')} /><select aria-label={t('dictionaryScope')} bind:value={dictionaryScope} onchange={() => void refreshDictionary()}><option value="project">{t('dictionaryCurrentProject')}</option><option value="all">{t('dictionaryAllProjects')}</option></select><select aria-label={t('dictionarySourceLanguage')} bind:value={dictionarySourceFilter} onchange={() => void refreshDictionary()}><option value="">{t('dictionaryAnySourceLanguage')}</option>{#each dictionarySourceLanguages as language}<option value={language}>{language}</option>{/each}</select><select aria-label={t('dictionaryTargetLanguage')} bind:value={dictionaryTargetFilter} onchange={() => void refreshDictionary()}><option value="">{t('dictionaryAnyTargetLanguage')}</option>{#each dictionaryTargetLanguages as language}<option value={language}>{language}</option>{/each}</select><select aria-label={t('dictionaryTags')} bind:value={dictionaryTagFilter} onchange={() => void refreshDictionary()}><option value="">{t('dictionaryAnyTag')}</option>{#each dictionaryAvailableTags as tag}<option value={tag}>{tag}</option>{/each}</select><button class="toolbar-action" onclick={() => void importDictionary()} disabled={dictionaryBusy || dictionaryScope === 'all'}>{t('dictionaryImport')}</button><button class="toolbar-action" onclick={() => void exportDictionary('csv')} disabled={dictionaryBusy || dictionaryScope === 'all'}>{t('dictionaryExportCsv')}</button><button class="toolbar-action" onclick={() => void exportDictionary('json')} disabled={dictionaryBusy || dictionaryScope === 'all'}>{t('dictionaryExportJson')}</button></div>
        <fieldset class="dictionary-highlight-settings"><legend>{t('dictionaryHighlightTags')}</legend>{#each dictionaryAvailableTags as tag (tag)}<label><input type="checkbox" checked={dictionaryHighlightTags.includes(tag)} onchange={(event) => void toggleDictionaryHighlightTag(tag, event.currentTarget.checked)} />{tag}</label>{/each}</fieldset>
        {#if dictionaryNotice}<p class="dictionary-notice" role="status">{dictionaryNotice}</p>{/if}
        {#if dictionaryImportIssues.length}<ul class="dictionary-import-issues" aria-label={t('dictionaryImportReport')}>{#each dictionaryImportIssues.slice(0, 20) as issue}<li>{t('dictionaryIssueRow').replace('{row}', String(issue.row))}: {issue.code === 'duplicate' ? t('dictionaryIssueDuplicate') : t('dictionaryIssueInvalid')}{#if issue.existing_entry_id !== null}<button class="dictionary-issue-action" onclick={() => void augmentDictionaryEntry(issue.existing_entry_id!)}>{t('dictionaryAugment')}</button>{/if}</li>{/each}{#if dictionaryImportIssues.length > 20}<li>{t('dictionaryIssueMore').replace('{count}', String(dictionaryImportIssues.length - 20))}</li>{/if}</ul>{/if}
        {#if dictionaryError}<p class="project-error" role="alert">{dictionaryError}</p>{/if}
        <div class="dictionary-layout">
          <form class="dictionary-form" onsubmit={(event) => { event.preventDefault(); void saveDictionaryEntry(); }}>
            <label><span>{t('dictionaryExpression')}</span><input bind:value={dictionaryDraft.expression} required /></label>
            <label><span>{t('dictionaryTranslation')}</span><input bind:value={dictionaryDraft.translation} required /></label>
            <div class="dictionary-languages"><label><span>{t('dictionarySourceLanguage')}</span><input bind:value={dictionaryDraft.source_language} required /></label><label><span>{t('dictionaryTargetLanguage')}</span><input bind:value={dictionaryDraft.target_language} required /></label></div>
            <label><span>{t('dictionaryAdditional')}</span><input value={dictionaryDraft.additional_values.join('; ')} oninput={(event) => dictionaryDraft.additional_values = event.currentTarget.value.split(';')} /></label>
            <label><span>{t('dictionaryTags')}</span><input value={dictionaryDraft.tags.join(', ')} oninput={(event) => dictionaryDraft.tags = event.currentTarget.value.split(',')} /></label>
            <label><span>{t('dictionaryContext')}</span><textarea bind:value={dictionaryDraft.context} rows="2"></textarea></label>
            <label><span>{t('dictionarySourceDocument')}</span><input bind:value={dictionaryDraft.source_document} /></label>
            <label><span>{t('dictionarySourceChapter')}</span><input bind:value={dictionaryDraft.source_chapter} /></label>
            <label><span>{t('dictionaryNote')}</span><textarea bind:value={dictionaryDraft.note} rows="2"></textarea></label>
            <div class="dictionary-form-actions"><button class="toolbar-action toolbar-action--primary" disabled={dictionaryBusy || !dictionaryDraft.expression.trim() || !dictionaryDraft.translation.trim()}>{dictionaryDraft.id === null ? t('dictionaryAdd') : t('dictionarySave')}</button><button type="button" class="toolbar-action" onclick={clearDictionaryForm}>{t('dictionaryClear')}</button></div>
          </form>
          <div class="dictionary-list" aria-label={t('dictionaryTitle')}>
            {#each dictionaryRows as row (`${row.project_path}:${row.entry.id}`)}
              <article class="dictionary-row"><div><strong>{row.entry.expression}</strong><span>{row.entry.translation}</span><small>{row.entry.tags.join(', ')} · {row.project_name}</small></div><button class="icon-action" title={t('dictionaryEdit')} onclick={() => editDictionaryEntry(row)}>{t('dictionaryEdit')}</button><button class="icon-action" title={t('dictionaryDelete')} onclick={() => void removeDictionaryEntry(row)}>{t('dictionaryDelete')}</button></article>
            {:else}<p class="tree-empty">{t('dictionaryEmpty')}</p>{/each}
          </div>
        </div>
      </dialog>
    </div>
  {/if}
  {#if translationOpen}
    <div class="modal-backdrop">
      <dialog open class="export-dialog translation-dialog" aria-labelledby="translation-title" onkeydown={(event) => { if (event.key === 'Escape' && !translationBusy) { translationOpen = false; translationApiKey = ''; } }}>
        <div class="translation-heading"><h2 id="translation-title">{translationMode === 'selection' ? t('translateSelection') : t('translateDocument')}</h2><button class="toolbar-action" onclick={() => { translationOpen = false; translationApiKey = ''; }} disabled={translationBusy}>{t('cancel')}</button></div>
        <p class="translation-disclosure">{translationProvider === 'libretranslate' ? t('translationLibreDisclosure') : translationProvider === 'ai' ? t('aiDisclosure') : `${t('translationDisclosure')} ${t('translationConnectionDisclosure')}`}</p>
        <div class="translation-fields">
          <label><span>{t('translationProvider')}</span><select value={translationProvider} onchange={(event) => chooseTranslationProvider(event.currentTarget.value)}><option value="google">Google Translate</option><option value="deepl">DeepL</option><option value="libretranslate">{t('translationLocalProvider')}</option>{#if translationMode === 'selection'}<option value="ai">AI</option>{/if}</select></label>
          {#if translationProvider === 'ai'}
            <label><span>{t('aiSelectConfig')}</span><select value={selectedAiProviderId} onchange={(event) => selectAiProvider(event.currentTarget.value)}>{#each aiProviders as provider (provider.id)}<option value={provider.id}>{provider.name}</option>{/each}</select></label>
            <label><span>{t('aiSelectPrompt')}</span><select value={selectedAiPromptId} onchange={(event) => selectAiPrompt(event.currentTarget.value)}>{#each aiPrompts.filter((prompt) => prompt.category === 'translation') as prompt (prompt.id)}<option value={prompt.id}>{prompt.name}</option>{/each}</select></label>
            <label class="translation-force"><input type="checkbox" bind:checked={aiIncludeContext} disabled={!activeAiPrompt()?.include_context} />{t('aiContext')}</label>
            <p class="translation-notice">{aiKeyStatusText(aiKeyStatus)} · <button class="toolbar-action" type="button" onclick={openAiSettings}>{t('aiOpenSettings')}</button></p>
          {:else}
            <label><span>{t('translationApiKey')}{translationProvider === 'libretranslate' ? ` · ${t('translationOptional')}` : ''}</span>{#if translationProvider === 'libretranslate'}<input type="password" value={localTranslatorKeys[selectedLocalTranslatorId] ?? ''} oninput={(event) => localTranslatorKeys[selectedLocalTranslatorId] = event.currentTarget.value} autocomplete="off" />{:else}<input type="password" bind:value={translationApiKey} autocomplete="off" />{/if}</label>
          {/if}
        {#if translationProvider === 'libretranslate'}
          <label><span>{t('translationLocalConfig')}</span><select value={selectedLocalTranslatorId} onchange={(event) => selectLocalTranslator(event.currentTarget.value)}>{#each localTranslators as config (config.id)}<option value={config.id}>{config.name}</option>{/each}</select></label>
          <div class="translation-fields"><label><span>{t('translationLocalName')}</span><input bind:value={localTranslatorName} maxlength="128" /></label><label><span>{t('translationModelLabel')}</span><input bind:value={localTranslatorModel} /></label><label><span>{t('translationTimeout')}</span><input type="number" min="1" max="600" bind:value={localTranslatorTimeout} /></label><label><span>{t('translationMaxTextBytes')}</span><input type="number" min="256" max="1000000" step="1024" bind:value={localTranslatorMaxText} /></label><label><span>{t('translationInterval')}</span><input type="number" min="0" max="60000" step="250" bind:value={localTranslatorDelay} /></label></div>
          <label class="translation-url-field"><span>{t('translationLibreEndpoint')}</span><input type="text" bind:value={libreTranslateUrl} autocomplete="url" spellcheck="false" /></label>
          <div class="translation-config-actions"><button class="toolbar-action" onclick={addLocalTranslator}>{t('translationAddConfig')}</button><button class="toolbar-action" onclick={saveLocalTranslator}>{t('translationSaveConfig')}</button></div>
        {/if}
          <label><span>{t('translationSourceLanguage')}</span><select bind:value={translationSourceLanguage}><option value="auto">{t('translationAutoDetect')}</option>{#if translationProvider === 'libretranslate' && translationLanguages.length}{#each translationLanguages as language (language.code)}<option value={language.code}>{language.name} ({language.code})</option>{/each}{:else}<option value="en">English</option><option value="ru">Русский</option><option value="de">Deutsch</option><option value="fr">Français</option><option value="es">Español</option><option value="ja">日本語</option><option value="zh">中文</option><option value="ko">한국어</option>{/if}</select></label>
          <label><span>{t('translationTargetLanguage')}</span><select bind:value={translationTargetLanguage}>{#if translationProvider === 'libretranslate' && translationLanguages.length}{#each translationLanguages as language (language.code)}<option value={language.code}>{language.name} ({language.code})</option>{/each}{:else}<option value="en">English</option><option value="ru">Русский</option><option value="de">Deutsch</option><option value="fr">Français</option><option value="es">Español</option><option value="ja">日本語</option><option value="zh">中文</option><option value="ko">한국어</option>{/if}</select></label>
          {#if translationMode === 'document'}
            <label><span>{t('translationBlockSize')}</span><input type="number" min="256" max="10000" step="256" bind:value={translationBlockSize} /></label>
            <label><span>{t('translationInterval')}</span><input type="number" min="0" max="60000" step="250" bind:value={translationInterval} /></label>
          {/if}
        </div>
        {#if translationMode === 'selection'}
          <label class="translation-text-label"><span>{t('translationSelectedText')}</span><textarea rows="4" readonly value={selectedText}></textarea></label>
          <label class="translation-force"><input type="checkbox" bind:checked={translationForce} />{t('translationForceRetry')}</label>
          {#if translationResult}<label class="translation-text-label"><span>{translationProvider === 'ai' ? t('aiStreamingResult') : t('translationResult')}</span><textarea rows="6" readonly value={translationResult}></textarea></label>{/if}
        {:else}
          <p class="translation-source-path">{selectedDocumentPath}</p>
          {#if translationJobs.length}<div class="translation-job-list" aria-label={t('translationJobs')}>
            <strong>{t('translationJobs')}</strong>
            {#each translationJobs as job (job.id)}
              <div class="translation-job-row"><span>{job.source_path} · {job.completed_blocks}/{job.total_blocks} · {t(`translationStatus_${job.status}` as MessageKey)}</span><button class="toolbar-action" onclick={() => { translationProvider = job.provider; libreTranslateUrl = job.provider_url || libreTranslateUrl; void createAndStartFullTranslation(false, job.id); }} disabled={translationBusy || (job.provider !== 'libretranslate' && !translationApiKey.trim())}>{t('translationResume')}</button>{#if job.failed_blocks}<button class="toolbar-action" onclick={() => { translationProvider = job.provider; libreTranslateUrl = job.provider_url || libreTranslateUrl; void createAndStartFullTranslation(true, job.id); }} disabled={translationBusy || (job.provider !== 'libretranslate' && !translationApiKey.trim())}>{t('translationRetryFailed')}</button>{#each job.failed_block_ordinals as ordinal}<button class="toolbar-action" onclick={() => { translationProvider = job.provider; libreTranslateUrl = job.provider_url || libreTranslateUrl; void createAndStartFullTranslation(false, job.id, ordinal); }} disabled={translationBusy || (job.provider !== 'libretranslate' && !translationApiKey.trim())}>{t('translationRetryBlock').replace('{block}', String(ordinal + 1))}</button>{/each}{/if}</div>
            {/each}
          </div>{/if}
        {/if}
        {#if translationNotice}<p class="translation-notice" role="status">{translationNotice}</p>{/if}
        {#if translationError}<p class="project-error" role="alert">{translationError}</p>{/if}
        <div class="export-dialog-actions">
          <button class="toolbar-action" onclick={() => void invoke('translate_cache_clear', { projectPath: projectSummary.path }).then(() => translationNotice = t('translationCacheCleared')).catch((error) => translationError = translationErrorText(error))}>{t('translationClearCache')}</button>
          <button class="toolbar-action" onclick={() => void testTranslationConnection()} disabled={(translationProvider !== 'libretranslate' && translationProvider !== 'ai' && !translationApiKey.trim()) || (translationProvider === 'ai' && !activeAiProvider()) || translationTesting || translationBusy}>{translationTesting ? t('loading') : t('translationTestConnection')}</button>
          {#if translationBusy}
            {#if translationMode === 'selection'}<button class="toolbar-action" onclick={() => void cancelSelectedTranslation()}>{t('translationCancel')}</button>{:else}<button class="toolbar-action" onclick={() => void stopTranslation('paused')}>{t('translationPause')}</button><button class="toolbar-action" onclick={() => void stopTranslation('cancelled')}>{t('translationCancel')}</button>{/if}
          {:else if translationMode === 'selection'}
            <button class="toolbar-action toolbar-action--primary" onclick={() => void startSelectedTranslation()} disabled={!selectedText.trim() || (translationProvider !== 'libretranslate' && translationProvider !== 'ai' && !translationApiKey.trim()) || (translationProvider === 'ai' && (!activeAiProvider() || !activeAiPrompt()))}>{t('translationStart')}</button>
          {:else}
            <button class="toolbar-action toolbar-action--primary" onclick={() => void createAndStartFullTranslation()} disabled={!selectedDocumentPath || (translationProvider !== 'libretranslate' && !translationApiKey.trim())}>{t('translationStart')}</button>
          {/if}
        </div>
      </dialog>
    </div>
  {/if}
  {#if historyOpen}
    <div class="modal-backdrop">
      <dialog open class="export-dialog history-dialog" aria-labelledby="history-title" onkeydown={(event) => { if (event.key === 'Escape') historyOpen = false; }}>
        <div class="translation-heading"><h2 id="history-title">{t('historyTitle')}</h2><button class="toolbar-action" type="button" onclick={() => historyOpen = false}>{t('historyClose')}</button></div>
        <p class="translation-source-path">{historyPath}</p>
        <label><span>{t('historyExitPolicy')}</span><select bind:value={historyExitPolicy} onchange={() => void persistProjectSettings()}><option value="ask">{t('historyExitPolicyAsk')}</option><option value="always">{t('historyExitPolicyAlways')}</option><option value="never">{t('historyExitPolicyNever')}</option></select></label>
        <div class="translation-fields">
          <label><span>{t('historyComment')}</span><input bind:value={historyComment} maxlength="2000" /></label>
          <button class="toolbar-action" type="button" onclick={() => void createHistoryVersion()} disabled={historyBusy}>{t('historyCreate')}</button>
        </div>
        {#if historyError}<p class="project-error" role="alert">{historyError}</p>{/if}
        {#if historyNotice}<p class="translation-notice" role="status">{historyNotice}</p>{/if}
        {#if historyLimitWarning}
          <p class="project-error" role="alert">{t('historyLimitWarning').replace('{limit}', '50')}</p>
          <div class="translation-config-actions"><button class="toolbar-action" type="button" onclick={() => void confirmHistoryLimit()} disabled={historyBusy}>{t('historyLimitConfirm')}</button><button class="toolbar-action" type="button" onclick={cancelHistoryLimit} disabled={historyBusy}>{t('cancel')}</button></div>
        {/if}
        {#if historyVersions.length}
          <div class="history-version-list">
            {#each historyVersions as version (version.id)}
              <div class:history-version--selected={historySelectedVersionId === version.id} class="history-version">
                <button type="button" class="history-version-main" onclick={() => historySelectedVersionId = version.id}>
                  <strong>{version.is_base ? t('historyBase') : (version.comment || historyDate(version.created_unix_ms))}</strong>
                  <span>{historyDate(version.created_unix_ms)} · {t('historyChanges').replace('{count}', String(version.changes.length))}</span>
                </button>
                <button class="toolbar-action" type="button" onclick={() => void restoreHistoryVersion(version)} disabled={historyBusy}>{t('historyRestore')}</button>
              </div>
            {/each}
          </div>
          {@const selected = selectedHistoryVersion()}
          {#if selected && selected.changes.length}
            <div class="history-diff">
              {#each selected.changes as change (change.id)}
                <div class="proofreading-line proofreading-line--old"><span>{t('proofreadingOld')}:</span><pre>{change.old_text || '∅'}</pre></div>
                <div class="proofreading-line proofreading-line--new"><span>{t('proofreadingNew')}:</span><pre>{change.new_text || '∅'}</pre></div>
              {/each}
            </div>
          {/if}
        {:else}
          <p class="translation-notice">{t('historyEmpty')}</p>
        {/if}
      </dialog>
    </div>
  {/if}
  {#if linkDialogOpen}
    <div class="modal-backdrop">
      <dialog open class="export-dialog history-dialog" aria-labelledby="links-title" onkeydown={(event) => { if (event.key === 'Escape') linkDialogOpen = false; }}>
        <div class="translation-heading"><h2 id="links-title">{t('linksTitle')}</h2><button class="toolbar-action" type="button" onclick={() => linkDialogOpen = false}>{t('historyClose')}</button></div>
        <p class="translation-source-path">{linkPath}</p>
        <div class="translation-fields">
          <label><span>{t('linkTarget')}</span><select bind:value={linkTargetPath}><option value="">—</option>{#each linkCandidates as candidate (candidate)}<option value={candidate}>{candidate}</option>{/each}</select></label>
          <button class="toolbar-action" type="button" onclick={() => void createLink()} disabled={!linkTargetPath || linkBusy}>{t('linkCreate')}</button>
        </div>
        {#if linkError}<p class="project-error" role="alert">{linkError}</p>{/if}
        {#if linkNotice}<p class="translation-notice" role="status">{linkNotice}</p>{/if}
        {#if links.length}
          <div class="history-version-list">
            {#each links as link (link.id)}
              <div class:history-version--selected={selectedLinkId === link.id} class="history-version">
                <button type="button" class="history-version-main" onclick={() => void selectLink(link)}>
                  <strong>{link.source_path}</strong>
                  <span>→ {link.target_path}</span>
                </button>
                <button class="toolbar-action" type="button" onclick={() => void deleteLink(link)}>{t('linkDelete')}</button>
              </div>
            {/each}
          </div>
          {#if selectedLinkId && linkBlocks.length}
            <h3>{t('linkBlocks')}</h3>
            <div class="history-diff">
              {#each linkBlocks as block (block.id)}
                <div class="link-block-row">
                  <span>{block.source_start}–{block.source_end} → {block.target_start}–{block.target_end}</span>
                  <span>{t('linkConfidence')}: {block.confidence.toFixed(2)} ({block.origin === 'manual' ? t('linkManual') : block.confidence >= 1 ? t('linkExact') : t('linkUncertain')})</span>
                  <button class="toolbar-action" type="button" onclick={() => void correctBlock(block)}>{t('linkCorrection')}</button>
                </div>
              {/each}
            </div>
          {/if}
        {:else}
          <p class="translation-notice">{t('linkNoLinks')}</p>
        {/if}
      </dialog>
    </div>
  {/if}
  {#if historyExitOpen}
    <div class="modal-backdrop">
      <dialog open class="export-dialog history-dialog" aria-labelledby="history-exit-title" onkeydown={(event) => { if (event.key === 'Escape' && !historyExitBusy) cancelHistoryExit(); }}>
        <div class="translation-heading"><h2 id="history-exit-title">{t('historyExitTitle')}</h2></div>
        {#if historyExitError}<p class="project-error" role="alert">{historyExitError}</p>{/if}
        {#if historyExitPending.some((item) => item.at_limit)}
          <p class="project-error" role="alert">{t('historyLimitWarning').replace('{limit}', '50')}</p>
        {/if}
        {#if historyExitPending.length}
          <p class="translation-notice">{t('historyExitChanged')}</p>
          <div class="history-pending-list">
            {#each historyExitPending as item (item.relative_path)}
              <div class="history-pending-row"><span>{item.relative_path}</span><span>+{item.added} / -{item.removed}</span></div>
            {/each}
          </div>
        {/if}
        <label class="translation-fields"><span>{t('historyComment')}</span><input bind:value={historyExitComment} maxlength="2000" /></label>
        <label class="translation-force"><input type="checkbox" bind:checked={historyExitRemember} />{t('historyExitRemember')}</label>
        <div class="export-dialog-actions">
          <button class="toolbar-action" type="button" onclick={cancelHistoryExit} disabled={historyExitBusy}>{t('historyExitCancel')}</button>
          <button class="toolbar-action" type="button" onclick={() => void exitWithoutHistory()} disabled={historyExitBusy}>{t('historyExitWithout')}</button>
          <button class="toolbar-action toolbar-action--primary" type="button" onclick={() => void createHistoryAndExit()} disabled={historyExitBusy || !historyExitPending.length}>{t('historyExitCreate')}</button>
        </div>
      </dialog>
    </div>
  {/if}
  {#if proofreadingOpen}
    <div class="modal-backdrop">
      <dialog open class="export-dialog proofreading-dialog" aria-labelledby="proofreading-title" onkeydown={(event) => { if (event.key === 'Escape' && !proofreadingBusy) proofreadingOpen = false; }}>
        <div class="translation-heading"><h2 id="proofreading-title">{t('proofreadingTitle')}</h2><button class="toolbar-action" type="button" onclick={() => proofreadingOpen = false} disabled={proofreadingBusy}>{t('aiDialogClose')}</button></div>
        <p class="translation-disclosure">{t('aiDisclosure')}</p>
        <div class="translation-fields">
          <label><span>{t('proofreadingPrompt')}</span><select value={proofreadingPromptId} onchange={(event) => proofreadingPromptId = event.currentTarget.value} disabled={proofreadingBusy}>{#each aiPrompts.filter((prompt) => prompt.category === 'proofreading') as prompt (prompt.id)}<option value={prompt.id}>{prompt.name}</option>{/each}</select></label>
          <label><span>{t('aiSelectConfig')}</span><select value={selectedAiProviderId} onchange={(event) => selectAiProvider(event.currentTarget.value)} disabled={proofreadingBusy}>{#each aiProviders as provider (provider.id)}<option value={provider.id}>{provider.name}</option>{/each}</select></label>
        </div>
        <div class="translation-fields">
          <label class="translation-force"><input type="checkbox" bind:checked={proofreadingScope.punctuation} disabled={proofreadingBusy} />{t('proofreadingPunctuation')}</label>
          <label class="translation-force"><input type="checkbox" bind:checked={proofreadingScope.spelling} disabled={proofreadingBusy} />{t('proofreadingSpelling')}</label>
          <label class="translation-force"><input type="checkbox" bind:checked={proofreadingScope.grammar} disabled={proofreadingBusy} />{t('proofreadingGrammar')}</label>
          <label class="translation-force"><input type="checkbox" bind:checked={proofreadingScope.comprehensive} disabled={proofreadingBusy} />{t('proofreadingComprehensive')}</label>
        </div>
        <label class="translation-text-label"><span>{t('proofreadingOriginal')}</span><textarea rows="5" readonly value={proofreadingOriginal}></textarea></label>
        {#if proofreadingBusy}<p class="translation-notice" role="status">{t('proofreadingRunning')}</p>{/if}
        {#if proofreadingResult && !proofreadingChanges.length && !proofreadingBusy}
          <label class="translation-text-label"><span>{t('proofreadingResult')}</span><textarea rows="5" readonly value={proofreadingResult}></textarea></label>
        {/if}
        {#if proofreadingChanges.length}
          <div class="proofreading-changes">
            {#each proofreadingChanges as change (change.id)}
              <label class="proofreading-change">
                <input type="checkbox" checked={proofreadingSelectedIds.includes(change.id)} onchange={(event) => toggleProofreadingChange(change.id, event.currentTarget.checked)} disabled={proofreadingBusy} />
                <div>
                  <div class="proofreading-change-title">{t('proofreadingChange')} #{change.id + 1}</div>
                  <div class="proofreading-line proofreading-line--old"><span>{t('proofreadingOld')}:</span><pre>{change.old_text || '∅'}</pre></div>
                  <div class="proofreading-line proofreading-line--new"><span>{t('proofreadingNew')}:</span><pre>{change.new_text || '∅'}</pre></div>
                </div>
              </label>
            {/each}
          </div>
        {/if}
        {#if proofreadingNotice}<p class="translation-notice" role="status">{proofreadingNotice}</p>{/if}
        {#if proofreadingError}<p class="project-error" role="alert">{proofreadingError}</p>{/if}
        <div class="export-dialog-actions">
          {#if proofreadingBusy}
            <button class="toolbar-action" type="button" onclick={() => void cancelProofreading()}>{t('translationCancel')}</button>
          {:else}
            <button class="toolbar-action" type="button" onclick={selectAllProofreading} disabled={!proofreadingChanges.length}>{t('proofreadingSelectAll')}</button>
            <button class="toolbar-action" type="button" onclick={rejectAllProofreading}>{t('proofreadingRejectAll')}</button>
            <button class="toolbar-action" type="button" onclick={applyProofreading} disabled={!proofreadingSelectedIds.length}>{t('proofreadingApplySelected')}</button>
            <button class="toolbar-action toolbar-action--primary" type="button" onclick={() => void startProofreading()} disabled={!activeAiProvider() || !proofreadingPromptId}>{t('proofreadingStart')}</button>
          {/if}
        </div>
      </dialog>
    </div>
  {/if}
  {#if aiSettingsOpen}
    <div class="modal-backdrop">
      <dialog open class="export-dialog ai-dialog" aria-labelledby="ai-settings-title" onkeydown={(event) => { if (event.key === 'Escape') aiSettingsOpen = false; }}>
        <div class="translation-heading"><h2 id="ai-settings-title">{t('aiSettingsTitle')}</h2><button class="toolbar-action" type="button" onclick={() => aiSettingsOpen = false}>{t('aiDialogClose')}</button></div>
        {#if aiSettingsError}<p class="project-error" role="alert">{aiSettingsError}</p>{/if}
        {#if aiSettingsNotice}<p class="translation-notice" role="status">{aiSettingsNotice}</p>{/if}
        <section class="ai-section">
          <div class="translation-heading"><h3>{t('aiProvider')}</h3><button class="toolbar-action" type="button" onclick={addAiProvider}>{t('aiAddProvider')}</button></div>
          {#if aiProviders.length}
            <label><span>{t('aiSelectConfig')}</span><select value={selectedAiProviderId} onchange={(event) => selectAiProvider(event.currentTarget.value)}>{#each aiProviders as provider (provider.id)}<option value={provider.id}>{provider.name}</option>{/each}</select></label>
          {:else}
            <p class="translation-notice">{t('aiNoProviders')}</p>
          {/if}
          <div class="translation-fields">
            <label><span>{t('aiProviderName')}</span><input bind:value={aiDraft.name} maxlength="128" /></label>
            <label><span>{t('aiProviderKind')}</span><select value={aiDraft.kind} onchange={(event) => changeAiKind(event.currentTarget.value as AiProviderKind)}><option value="openai">OpenAI</option><option value="ollama">Ollama</option><option value="compatible">Compatible</option></select></label>
            <label><span>{t('aiBaseUrl')}</span><input bind:value={aiDraft.base_url} autocomplete="url" spellcheck="false" /></label>
            <label><span>{t('aiModel')}</span><input bind:value={aiDraft.model} placeholder={t('aiModelPlaceholder')} maxlength="200" /></label>
            <label><span>{t('aiTimeout')}</span><input type="number" min="1" max="600" bind:value={aiDraft.timeout_seconds} /></label>
          </div>
          <div class="translation-fields">
            <label class="translation-force"><input type="checkbox" bind:checked={aiDraft.use_dictionary} />{t('aiUseDictionary')}</label>
            <label class="translation-force"><input type="checkbox" bind:checked={aiDraft.streaming} />{t('aiStreaming')}</label>
          </div>
          {#if aiDraft.kind !== 'ollama'}
            <div class="translation-fields">
              <label><span>{t('aiApiKey')}</span><input type="password" bind:value={aiApiKey} autocomplete="off" /></label>
              <label class="translation-force"><input type="checkbox" bind:checked={aiKeyPersist} />{t('aiKeyPersist')}</label>
            </div>
            <p class="translation-notice">{aiKeyStatusText(aiKeyStatus)}</p>
            <div class="translation-config-actions"><button class="toolbar-action" type="button" onclick={() => void saveAiKey()} disabled={!aiApiKey.trim()}>{t('aiKeySave')}</button><button class="toolbar-action" type="button" onclick={() => void deleteAiKey()} disabled={aiKeyStatus === 'missing'}>{t('aiKeyDelete')}</button></div>
          {/if}
          {#if aiModels.length}
            <label><span>{t('aiModelsAvailable')}</span><select value={aiDraft.model} onchange={(event) => aiDraft = { ...aiDraft, model: event.currentTarget.value }}>{#each aiModels as model (model)}<option value={model}>{model}</option>{/each}</select></label>
          {/if}
          <div class="translation-config-actions"><button class="toolbar-action" type="button" onclick={() => void testAiConnection()} disabled={aiTesting}>{aiTesting ? t('loading') : t('aiTestConnection')}</button><button class="toolbar-action toolbar-action--primary" type="button" onclick={() => void saveAiProvider()}>{t('aiSaveProvider')}</button><button class="toolbar-action" type="button" onclick={() => void deleteAiProvider()}>{t('aiDeleteProvider')}</button></div>
        </section>
        <section class="ai-section">
          <div class="translation-heading"><h3>{t('aiPromptsTitle')}</h3><button class="toolbar-action" type="button" onclick={addAiPrompt}>{t('aiAddPrompt')}</button></div>
          {#if aiPrompts.length}
            <label><span>{t('aiSelectPrompt')}</span><select value={selectedAiPromptId} onchange={(event) => selectAiPrompt(event.currentTarget.value)}>{#each aiPrompts as prompt (prompt.id)}<option value={prompt.id}>{prompt.name}</option>{/each}</select></label>
          {:else}
            <p class="translation-notice">{t('aiNoPrompts')}</p>
          {/if}
          {#if aiPromptError}<p class="project-error" role="alert">{aiPromptError}</p>{/if}
          {#if aiPromptNotice}<p class="translation-notice" role="status">{aiPromptNotice}</p>{/if}
          <div class="translation-fields">
            <label><span>{t('aiPromptName')}</span><input bind:value={aiPromptDraft.name} maxlength="128" /></label>
            <label><span>{t('aiPromptCategory')}</span><select value={aiPromptDraft.category} onchange={(event) => aiPromptDraft = { ...aiPromptDraft, category: event.currentTarget.value as AiPromptCategory }}>{#each aiPromptCategories() as category (category.value)}<option value={category.value}>{category.label}</option>{/each}</select></label>
          </div>
          <label class="translation-text-label"><span>{t('aiPromptInstruction')}</span><textarea rows="7" bind:value={aiPromptDraft.instruction}></textarea></label>
          <p class="translation-notice"><strong>{t('aiPromptVariables')}:</strong> {t('aiPromptVariablesHint')}</p>
          <div class="translation-fields">
            <label class="translation-force"><input type="checkbox" bind:checked={aiPromptDraft.use_dictionary} />{t('aiPromptUseDictionary')}</label>
            <label class="translation-force"><input type="checkbox" bind:checked={aiPromptDraft.include_context} />{t('aiPromptIncludeContext')}</label>
            <label class="translation-force"><input type="checkbox" bind:checked={aiPromptDraft.show_in_context_menu} />{t('aiPromptShowInMenu')}</label>
          </div>
          <div class="translation-config-actions"><button class="toolbar-action toolbar-action--primary" type="button" onclick={() => void saveAiPrompt()}>{t('aiSavePrompt')}</button><button class="toolbar-action" type="button" onclick={() => void deleteAiPrompt()}>{t('aiDeletePrompt')}</button></div>
        </section>
      </dialog>
    </div>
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
  {#if aiContextMenu}
    <div class="ai-context-menu" style={`left:${aiContextMenu.x}px; top:${aiContextMenu.y}px`}>
      <button type="button" onclick={() => openAiTranslationFromMenu()}>{t('aiMenuTranslate')}</button>
      <button type="button" onclick={openProofreadingFromMenu}>{t('aiProofreading')}</button>
      {#if aiPrompts.some((prompt) => prompt.show_in_context_menu && prompt.category === 'translation')}
        <div class="ai-context-title">{t('aiMenuPrompts')}</div>
        {#each aiPrompts.filter((prompt) => prompt.show_in_context_menu && prompt.category === 'translation') as prompt (prompt.id)}
          <button type="button" onclick={() => openAiTranslationFromMenu(prompt.id)}>{prompt.name}</button>
        {/each}
      {/if}
    </div>
  {/if}
</div>
