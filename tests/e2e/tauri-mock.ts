import type { Page } from '@playwright/test';

export async function installTauriMock(page: Page) {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (...args: unknown[]) => void>();
    const settings = {
      schema_version: 1,
      locale: 'en',
      theme: 'system',
      recent_projects: [],
      libretranslate_url: 'http://127.0.0.1:5000',
      local_translators: [
        {
          id: 'local-default',
          name: 'Local server',
          base_url: 'http://127.0.0.1:5000',
          model_label: '',
          timeout_seconds: 120,
          max_text_bytes: 100000,
          request_delay_ms: 0,
        },
      ],
      ai_providers: [],
    };
    const entries = [
      { relative_path: 'originals', name: 'originals', directory: true },
      { relative_path: 'translations', name: 'translations', directory: true },
      { relative_path: 'translations/chapter.md', name: 'chapter.md', directory: false },
      { relative_path: 'exports', name: 'exports', directory: true },
    ];
    const internals = {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: (callback: (...args: unknown[]) => void) => {
        const id = callbacks.size + 1;
        callbacks.set(id, callback);
        return id;
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
      invoke: async (command: string) => {
        switch (command) {
          case 'plugin:event|listen':
          case 'plugin:event|unlisten':
            return 1;
          case 'plugin:dialog|open':
            return 'C:\\Book';
          case 'get_global_settings':
            return settings;
          case 'get_project_settings':
            return { schema_version: 1, reader_font_size_px: null, ai_prompts: [], history_exit_policy: 'ask' };
          case 'open_project':
            return { path: 'C:\\Book', manifest: { schema_version: 1, name: 'Book' } };
          case 'list_project_documents':
            return entries;
          case 'get_workspace_session':
            return { schema_version: 1, layout: null };
          case 'get_dictionary_highlight_tags':
            return ['name'];
          case 'find_dictionary_text_matches':
          case 'list_dictionary_entries':
          case 'history_all_links':
          case 'history_pending_documents':
            return [];
          default:
            return null;
        }
      },
    };
    (window as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: () => undefined,
    };
    (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = internals;
  });
}