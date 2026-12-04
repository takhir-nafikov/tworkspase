use crate::secrets::{AiKeySaveResult, AiKeyStatus, AiSecrets};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tworkspace_core::ai::{
    self, AiConnectionResult, AiError, AiPromptTemplate, AiProviderConfig, AiTranslationRequest,
};
use tworkspace_core::project::{FileSystemProjectRepository, ProjectRepository};
use tworkspace_core::settings::{load_global_settings, load_project_settings};

#[derive(Default)]
pub struct AiTasks(Arc<Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>>);

#[derive(Clone, Serialize)]
struct AiEvent {
    task_id: String,
    status: String,
    delta: Option<String>,
    text: Option<String>,
    error_code: Option<String>,
    retry_after_seconds: Option<u64>,
    cached: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiTranslateOptions {
    pub config_id: String,
    pub prompt_id: String,
    pub source_language: String,
    pub target_language: String,
    pub text: String,
    pub include_context: bool,
    pub previous_paragraph: String,
    pub next_paragraph: String,
    pub force: bool,
    #[serde(default)]
    pub scope: Vec<String>,
}

fn ai_error_text(error: &AiError) -> String {
    match error.retry_after_seconds {
        Some(seconds) => format!("{}:{}", error.code, seconds),
        None => error.code.to_string(),
    }
}

fn settings_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_config_dir()
        .map_err(|_| "ai_settings_error".to_string())
}

#[tauri::command]
pub fn ai_key_set(
    secrets: State<'_, AiSecrets>,
    config_id: String,
    key: String,
    persist: bool,
) -> Result<AiKeySaveResult, String> {
    if key.chars().count() > 4096 {
        return Err("ai_key_too_long".into());
    }
    Ok(secrets.set_key(&config_id, &key, persist))
}

#[tauri::command]
pub fn ai_key_status(secrets: State<'_, AiSecrets>, config_id: String) -> AiKeyStatus {
    secrets.status(&config_id)
}

#[tauri::command]
pub fn ai_key_delete(secrets: State<'_, AiSecrets>, config_id: String) -> Result<(), String> {
    secrets.delete_key(&config_id)
}

#[tauri::command]
pub fn ai_validate_prompt(prompt: AiPromptTemplate) -> Result<(), String> {
    ai::validate_ai_prompt(&prompt)
}

#[tauri::command]
pub async fn ai_test_connection(
    app: AppHandle,
    secrets: State<'_, AiSecrets>,
    config: AiProviderConfig,
    api_key: String,
) -> Result<AiConnectionResult, String> {
    let (config, key) = if api_key.is_empty() {
        let settings = load_global_settings(&settings_dir(&app)?)
            .map_err(|_| "ai_settings_error".to_string())?;
        match settings
            .ai_providers
            .iter()
            .find(|saved| saved.id == config.id)
        {
            Some(saved) if saved.kind == config.kind && saved.base_url == config.base_url => {
                let key = secrets.get_key(&saved.id);
                (config, key)
            }
            _ => (config, String::new()),
        }
    } else {
        (config, api_key)
    };
    if !ai::validate_ai_config(&config) {
        return Err("ai_invalid_config".into());
    }
    ai::list_models(&config, &key)
        .await
        .map_err(|error| ai_error_text(&error))
}

#[tauri::command]
pub fn ai_cache_clear(project_path: String) -> Result<(), String> {
    ai::clear_cache(Path::new(&project_path)).map_err(|error| ai_error_text(&error))
}

fn start_ai_request(
    app: AppHandle,
    tasks: &AiTasks,
    secrets: &AiSecrets,
    project_path: String,
    task_id: String,
    options: AiTranslateOptions,
    expected_category: ai::AiPromptCategory,
) -> Result<(), String> {
    if task_id.trim().is_empty()
        || options.text.trim().is_empty()
        || options.text.len() > ai::MAX_AI_TEXT_BYTES
        || options.previous_paragraph.len() > 20_000
        || options.next_paragraph.len() > 20_000
    {
        return Err("ai_invalid_request".into());
    }
    let project = FileSystemProjectRepository
        .open(Path::new(&project_path))
        .map_err(|_| "not_project".to_string())?;
    let settings =
        load_global_settings(&settings_dir(&app)?).map_err(|_| "ai_settings_error".to_string())?;
    let config = settings
        .ai_providers
        .iter()
        .find(|config| config.id == options.config_id)
        .cloned()
        .ok_or_else(|| "ai_config_missing".to_string())?;
    let project_settings =
        load_project_settings(&project.path).map_err(|_| "ai_prompt_missing".to_string())?;
    let prompt = project_settings
        .ai_prompts
        .iter()
        .find(|prompt| prompt.id == options.prompt_id)
        .cloned()
        .ok_or_else(|| "ai_prompt_missing".to_string())?;
    if prompt.category != expected_category {
        return Err("ai_prompt_wrong_category".into());
    }
    let extra_instruction = if expected_category == ai::AiPromptCategory::Proofreading {
        let allowed = ["punctuation", "spelling", "grammar", "comprehensive"];
        let selected = options
            .scope
            .iter()
            .filter(|scope| allowed.contains(&scope.as_str()))
            .map(String::as_str)
            .collect::<Vec<_>>();
        let scope = if selected.is_empty() {
            allowed.join(", ")
        } else {
            selected.join(", ")
        };
        format!(
            "Review scope: {scope}. Return only the corrected text, without commentary or Markdown fences."
        )
    } else {
        String::new()
    };
    let context = if options.include_context && prompt.include_context {
        format!(
            "{}\n{}",
            options.previous_paragraph.trim(),
            options.next_paragraph.trim()
        )
    } else {
        String::new()
    };
    let dictionary = if config.use_dictionary && prompt.use_dictionary {
        ai::relevant_dictionary_terms(
            &project.path,
            &options.source_language,
            &options.target_language,
            &options.text,
            &context,
            ai::MAX_AI_DICTIONARY_TERMS,
        )
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    let request = AiTranslationRequest {
        config: config.clone(),
        prompt,
        source_language: options.source_language,
        target_language: options.target_language,
        text: options.text,
        previous_paragraph: options.previous_paragraph,
        next_paragraph: options.next_paragraph,
        dictionary,
        include_context: options.include_context,
        extra_instruction,
    };
    let api_key = secrets.get_key(&config.id);
    if config.kind == ai::AiProviderKind::OpenAi && api_key.trim().is_empty() {
        return Err("ai_auth_error".into());
    }
    let cached = if options.force {
        None
    } else {
        ai::get_cached(&project.path, &request).map_err(|error| ai_error_text(&error))?
    };
    let mut active = tasks.0.lock().map_err(|_| "ai_task_error".to_string())?;
    if active.contains_key(&task_id) {
        return Err("ai_task_exists".into());
    }
    if let Some(text) = cached {
        app.emit(
            "ai-task",
            AiEvent {
                task_id,
                status: "complete".into(),
                delta: None,
                text: Some(text),
                error_code: None,
                retry_after_seconds: None,
                cached: true,
            },
        )
        .map_err(|_| "ai_task_error".to_string())?;
        return Ok(());
    }
    let active_tasks = Arc::clone(&tasks.0);
    let event_id = task_id.clone();
    let event_app = app.clone();
    let cache_path = project.path.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let result = request
            .translate(&api_key, |delta| {
                let _ = event_app.emit(
                    "ai-task",
                    AiEvent {
                        task_id: event_id.clone(),
                        status: "chunk".into(),
                        delta: Some(delta.to_string()),
                        text: None,
                        error_code: None,
                        retry_after_seconds: None,
                        cached: false,
                    },
                );
            })
            .await;
        let event = match result {
            Ok(text) => {
                let _ = ai::save_cached(&cache_path, &request, &text);
                AiEvent {
                    task_id: event_id.clone(),
                    status: "complete".into(),
                    delta: None,
                    text: Some(text),
                    error_code: None,
                    retry_after_seconds: None,
                    cached: false,
                }
            }
            Err(error) => AiEvent {
                task_id: event_id.clone(),
                status: "failed".into(),
                delta: None,
                text: None,
                error_code: Some(error.code.into()),
                retry_after_seconds: error.retry_after_seconds,
                cached: false,
            },
        };
        let _ = event_app.emit("ai-task", event);
        if let Ok(mut active) = active_tasks.lock() {
            active.remove(&event_id);
        }
    });
    active.insert(task_id, handle);
    Ok(())
}

#[tauri::command]
pub fn start_ai_translation(
    app: AppHandle,
    tasks: State<'_, AiTasks>,
    secrets: State<'_, AiSecrets>,
    project_path: String,
    task_id: String,
    options: AiTranslateOptions,
) -> Result<(), String> {
    start_ai_request(
        app,
        tasks.inner(),
        secrets.inner(),
        project_path,
        task_id,
        options,
        ai::AiPromptCategory::Translation,
    )
}

#[tauri::command]
pub fn start_ai_proofreading(
    app: AppHandle,
    tasks: State<'_, AiTasks>,
    secrets: State<'_, AiSecrets>,
    project_path: String,
    task_id: String,
    options: AiTranslateOptions,
) -> Result<(), String> {
    start_ai_request(
        app,
        tasks.inner(),
        secrets.inner(),
        project_path,
        task_id,
        options,
        ai::AiPromptCategory::Proofreading,
    )
}

#[tauri::command]
pub fn cancel_ai_translation(tasks: State<'_, AiTasks>, task_id: String) -> Result<(), String> {
    let handle = tasks
        .0
        .lock()
        .map_err(|_| "ai_task_error".to_string())?
        .remove(&task_id)
        .ok_or_else(|| "ai_task_missing".to_string())?;
    handle.abort();
    Ok(())
}
