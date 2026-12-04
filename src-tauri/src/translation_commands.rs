use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use tworkspace_core::ai;
use tworkspace_core::documents::{read_document, write_document};
use tworkspace_core::translation::{
    self, NewTranslationJob, TranslationJob, TranslationProviderId, TranslationRequest,
    TranslationResult,
};
#[derive(Default)]
pub struct TranslationTasks(Arc<Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>>);

#[derive(Clone, Serialize, Deserialize)]
struct TranslationEvent {
    task_id: String,
    job_id: Option<String>,
    status: String,
    translated_text: Option<String>,
    error_code: Option<String>,
    retry_after_seconds: Option<u64>,
    completed_blocks: Option<usize>,
    total_blocks: Option<usize>,
    output_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationRunOptions {
    api_key: String,
    retry_failed: bool,
    retry_ordinal: Option<usize>,
    interval_ms: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTranslationOptions {
    provider: String,
    provider_config_id: String,
    provider_url: String,
    timeout_seconds: u16,
    max_text_bytes: u32,
    block_size: usize,
}

fn translation_error_text(error: &translation::TranslationError) -> String {
    match error.retry_after_seconds {
        Some(seconds) => format!("{}:{}", error.code, seconds),
        None => error.code.to_string(),
    }
}

#[tauri::command]
pub fn start_selected_translation(
    app: AppHandle,
    tasks: State<'_, TranslationTasks>,
    project_path: String,
    task_id: String,
    request: TranslationRequest,
) -> Result<(), String> {
    if task_id.trim().is_empty() || request.text.trim().is_empty() {
        return Err("translation_invalid_request".into());
    }
    let cached_result = if request.force {
        None
    } else {
        translation::get_cached(std::path::Path::new(&project_path), &request)
            .map_err(|error| translation_error_text(&error))?
    };
    let mut active = tasks.0.lock().map_err(|_| "translation_task_error")?;
    if active.contains_key(&task_id) {
        return Err("translation_task_exists".into());
    }
    let active_tasks = Arc::clone(&tasks.0);
    let event_id = task_id.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let result = if let Some(value) = cached_result {
            Ok(TranslationResult {
                translated_text: value,
                cached: true,
            })
        } else {
            translation::translate(&request)
                .await
                .map(|translated_text| {
                    let _ = translation::save_cached(
                        std::path::Path::new(&project_path),
                        &request,
                        &translated_text,
                    );
                    TranslationResult {
                        translated_text,
                        cached: false,
                    }
                })
        };
        let event = match result {
            Ok(value) => TranslationEvent {
                task_id: event_id.clone(),
                job_id: None,
                status: "complete".into(),
                translated_text: Some(value.translated_text),
                error_code: None,
                retry_after_seconds: None,
                completed_blocks: None,
                total_blocks: None,
                output_path: None,
            },
            Err(error) => TranslationEvent {
                task_id: event_id.clone(),
                job_id: None,
                status: "failed".into(),
                translated_text: None,
                error_code: Some(error.code.into()),
                retry_after_seconds: error.retry_after_seconds,
                completed_blocks: None,
                total_blocks: None,
                output_path: None,
            },
        };
        let _ = app.emit("translation-task", event);
        if let Ok(mut active) = active_tasks.lock() {
            active.remove(&event_id);
        }
    });
    active.insert(task_id, handle);
    Ok(())
}

#[tauri::command]
pub fn cancel_translation_task(
    tasks: State<'_, TranslationTasks>,
    task_id: String,
) -> Result<(), String> {
    let handle = tasks
        .0
        .lock()
        .map_err(|_| "translation_task_error")?
        .remove(&task_id)
        .ok_or_else(|| "translation_task_not_found".to_string())?;
    handle.inner().abort();
    Ok(())
}

#[tauri::command]
pub fn translate_cache_clear(project_path: String) -> Result<(), String> {
    let path = std::path::Path::new(&project_path);
    translation::clear_cache(path).map_err(|error| translation_error_text(&error))?;
    ai::clear_cache(path).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn test_translation_connection(
    provider: String,
    api_key: String,
    provider_url: String,
    timeout_seconds: u16,
) -> Result<Vec<translation::TranslationLanguage>, String> {
    let provider = match provider.as_str() {
        "google" => TranslationProviderId::Google,
        "deepl" => TranslationProviderId::DeepL,
        "libretranslate" => TranslationProviderId::LibreTranslate,
        _ => return Err("translation_invalid_provider".into()),
    };
    translation::check_connection(provider, &api_key, &provider_url, timeout_seconds)
        .await
        .map_err(|error| translation_error_text(&error))
}

#[tauri::command]
pub fn list_translation_jobs(project_path: String) -> Result<Vec<TranslationJob>, String> {
    translation::list_jobs(std::path::Path::new(&project_path))
        .map_err(|error| translation_error_text(&error))
}

#[tauri::command]
pub fn create_full_translation_job(
    project_path: String,
    source_path: String,
    source_language: String,
    target_language: String,
    options: NewTranslationOptions,
) -> Result<TranslationJob, String> {
    let NewTranslationOptions {
        provider,
        provider_config_id,
        provider_url,
        timeout_seconds,
        max_text_bytes,
        block_size,
    } = options;
    let provider = match provider.as_str() {
        "google" => TranslationProviderId::Google,
        "deepl" => TranslationProviderId::DeepL,
        "libretranslate" => TranslationProviderId::LibreTranslate,
        _ => return Err("translation_invalid_provider".into()),
    };
    if provider == TranslationProviderId::LibreTranslate
        && !tworkspace_core::settings::is_valid_libretranslate_url(&provider_url)
    {
        return Err("translation_invalid_endpoint".into());
    }
    if provider == TranslationProviderId::LibreTranslate
        && (provider_config_id.trim().is_empty() || provider_config_id.len() > 128)
    {
        return Err("translation_invalid_request".into());
    }
    if provider == TranslationProviderId::LibreTranslate
        && (timeout_seconds == 0
            || timeout_seconds > 600
            || max_text_bytes == 0
            || max_text_bytes > 1_000_000)
    {
        return Err("translation_invalid_request".into());
    }
    if !matches!(
        std::path::Path::new(&source_path)
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "md" | "markdown" | "txt"
    ) {
        return Err("translation_text_document_required".into());
    }
    let source = read_document(std::path::Path::new(&project_path), &source_path)
        .map_err(|error| error.to_string())?;
    let sequence = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let name = std::path::Path::new(&source_path)
        .file_stem()
        .and_then(|v| v.to_str())
        .ok_or("translation_invalid_source")?;
    let name = name.chars().take(170).collect::<String>();
    let output_path = format!("translations/{name}.translated-{sequence}.md");
    if std::path::Path::new(&project_path)
        .join(&output_path)
        .exists()
    {
        return Err("translation_output_exists".into());
    }
    let job_id = format!(
        "translation-{}-{}",
        sequence,
        &translation::source_hash(&format!("{}:{}", source_path, source.modified_unix_ms))[..12]
    );
    let job = translation::create_job(
        std::path::Path::new(&project_path),
        &NewTranslationJob {
            id: &job_id,
            source_path: &source_path,
            output_path: &output_path,
            source: &source.content,
            source_language: &source_language,
            target_language: &target_language,
            provider,
            provider_config_id: &provider_config_id,
            provider_url: &provider_url,
            timeout_seconds,
            max_text_bytes,
            block_size,
        },
    )
    .map_err(|error| translation_error_text(&error))?;
    let initial_output =
        translation::translated_document(std::path::Path::new(&project_path), &job_id)
            .map_err(|error| translation_error_text(&error))?;
    if let Err(error) = write_document(
        std::path::Path::new(&project_path),
        &output_path,
        None,
        &initial_output,
    ) {
        let _ = translation::delete_job(std::path::Path::new(&project_path), &job_id);
        return Err(error.to_string());
    }
    translation::set_output_hash(
        std::path::Path::new(&project_path),
        &job_id,
        &translation::source_hash(&initial_output),
    )
    .map_err(|error| translation_error_text(&error))?;
    Ok(job)
}

#[tauri::command]
pub fn start_full_translation_job(
    app: AppHandle,
    tasks: State<'_, TranslationTasks>,
    project_path: String,
    job_id: String,
    options: TranslationRunOptions,
) -> Result<(), String> {
    let TranslationRunOptions {
        api_key,
        retry_failed,
        retry_ordinal,
        interval_ms,
    } = options;
    let mut active = tasks.0.lock().map_err(|_| "translation_task_error")?;
    if active.contains_key(&job_id) {
        return Err("translation_task_exists".into());
    }
    let job = translation::get_job(std::path::Path::new(&project_path), &job_id)
        .map_err(|error| translation_error_text(&error))?
        .ok_or("translation_job_not_found")?;
    if job.provider != TranslationProviderId::LibreTranslate && api_key.trim().is_empty() {
        return Err("translation_auth_error".into());
    }
    if let Some(retry_at) = job.retry_after_unix_ms {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        if retry_at > now {
            let remaining = ((retry_at - now + 999) / 1000) as u64;
            return Err(format!("translation_retry_after:{remaining}"));
        }
        translation::clear_retry_after(std::path::Path::new(&project_path), &job_id)
            .map_err(|error| translation_error_text(&error))?;
    }
    let source = read_document(std::path::Path::new(&project_path), &job.source_path)
        .map_err(|error| error.to_string())?;
    if translation::source_hash(&source.content) != job.source_hash {
        translation::set_job_status(
            std::path::Path::new(&project_path),
            &job_id,
            "source_changed",
            Some("translation_source_changed"),
        )
        .map_err(|error| translation_error_text(&error))?;
        return Err("translation_source_changed".into());
    }
    if let Err(error) = translation::sync_job_output(std::path::Path::new(&project_path), &job_id) {
        translation::set_job_status(
            std::path::Path::new(&project_path),
            &job_id,
            "partial",
            Some(error.code),
        )
        .map_err(|status_error| translation_error_text(&status_error))?;
        return Err(translation_error_text(&error));
    }
    translation::set_job_status(
        std::path::Path::new(&project_path),
        &job_id,
        "running",
        None,
    )
    .map_err(|error| translation_error_text(&error))?;
    let event_id = job_id.clone();
    let task_id = job_id.clone();
    let active_tasks = Arc::clone(&tasks.0);
    let project_for_task = project_path.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let root = std::path::Path::new(&project_for_task);
        let job = match translation::get_job(root, &event_id) {
            Ok(Some(job)) => job,
            _ => return,
        };
        let mut failed = None;
        loop {
            match read_document(root, &job.source_path) {
                Ok(current) if translation::source_hash(&current.content) == job.source_hash => {}
                _ => {
                    let _ = translation::set_job_status(
                        root,
                        &event_id,
                        "source_changed",
                        Some("translation_source_changed"),
                    );
                    failed = Some(translation::TranslationError {
                        code: "translation_source_changed",
                        retry_after_seconds: None,
                    });
                    break;
                }
            }
            let next = translation::next_block(root, &event_id, retry_failed, retry_ordinal)
                .ok()
                .flatten();
            let Some(block) = next else { break };
            let request = TranslationRequest {
                provider: job.provider,
                source_language: job.source_language.clone(),
                target_language: job.target_language.clone(),
                text: block.text.clone(),
                api_key: api_key.clone(),
                provider_url: job.provider_url.clone(),
                provider_config_id: job.provider_config_id.clone(),
                timeout_seconds: job.timeout_seconds,
                max_text_bytes: job.max_text_bytes,
                force: false,
            };
            let cached = translation::get_cached(root, &request).ok().flatten();
            let mut result = cached.clone().map(Ok).unwrap_or_else(|| {
                Err(translation::TranslationError {
                    code: "translation_provider_error",
                    retry_after_seconds: None,
                })
            });
            if cached.is_none() {
                for attempt in 0..3u64 {
                    result = translation::translate(&request).await;
                    match result {
                        Ok(ref translated) => {
                            let _ = translation::save_cached(root, &request, translated);
                            break;
                        }
                        Err(ref error)
                            if error.code == "translation_quota"
                                || error.code == "translation_quota_or_permission" =>
                        {
                            break
                        }
                        Err(ref error)
                            if !["translation_network_error", "translation_provider_error"]
                                .contains(&error.code) =>
                        {
                            break
                        }
                        Err(_) if attempt < 2 => {
                            let wait_ms = result
                                .as_ref()
                                .err()
                                .and_then(|error| error.retry_after_seconds)
                                .map(|seconds| seconds.saturating_mul(1000).min(120_000))
                                .unwrap_or(750 * (1 << attempt));
                            let _ = tauri::async_runtime::spawn_blocking(move || {
                                std::thread::sleep(Duration::from_millis(wait_ms))
                            })
                            .await;
                        }
                        Err(_) => break,
                    }
                }
            }
            match result {
                Ok(translated) => {
                    if let Err(error) =
                        translation::save_block(root, &event_id, block.ordinal, &translated)
                    {
                        failed = Some(error);
                        break;
                    }
                    if let Err(error) = translation::sync_job_output(root, &event_id) {
                        failed = Some(error);
                        break;
                    }
                }
                Err(error) => {
                    let _ = translation::fail_block(root, &event_id, block.ordinal, error.code);
                    failed = Some(error);
                    break;
                }
            }
            let latest_job = translation::get_job(root, &event_id).ok().flatten();
            let (done, total) = latest_job
                .map(|item| (item.completed_blocks, item.total_blocks))
                .unwrap_or_default();
            let _ = app.emit(
                "translation-task",
                TranslationEvent {
                    task_id: task_id.clone(),
                    job_id: Some(event_id.clone()),
                    status: "progress".into(),
                    translated_text: None,
                    error_code: None,
                    retry_after_seconds: None,
                    completed_blocks: Some(done),
                    total_blocks: Some(total),
                    output_path: Some(job.output_path.clone()),
                },
            );
            if interval_ms > 0 {
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    std::thread::sleep(Duration::from_millis(interval_ms.min(60_000)))
                })
                .await;
            }
        }
        if let Err(error) = translation::sync_job_output(root, &event_id) {
            failed = Some(error);
        }
        let latest = translation::get_job(root, &event_id).ok().flatten();
        let status = if let Some(ref error) = failed {
            let status = if error.code == "translation_source_changed" {
                "source_changed"
            } else if error.code == "translation_quota"
                || error.code == "translation_quota_or_permission"
            {
                "quota_paused"
            } else {
                "partial"
            };
            let _ = translation::set_job_status(root, &event_id, status, Some(error.code));
            if status == "quota_paused" {
                if let Some(seconds) = error.retry_after_seconds {
                    let _ = translation::set_retry_after(root, &event_id, seconds);
                }
            }
            status.to_string()
        } else {
            let complete = latest
                .as_ref()
                .is_some_and(|item| item.completed_blocks == item.total_blocks);
            let has_failed = latest.as_ref().is_some_and(|item| item.failed_blocks > 0);
            let status = if complete {
                "completed"
            } else if retry_failed || retry_ordinal.is_some() || has_failed {
                "partial"
            } else {
                "paused"
            };
            let _ = translation::set_job_status(root, &event_id, status, None);
            status.to_string()
        };
        let current = translation::get_job(root, &event_id).ok().flatten();
        if let Some(item) = current {
            let _ = app.emit(
                "translation-task",
                TranslationEvent {
                    task_id: task_id.clone(),
                    job_id: Some(event_id.clone()),
                    status,
                    translated_text: None,
                    error_code: failed.as_ref().map(|error| error.code.into()),
                    retry_after_seconds: failed.and_then(|error| error.retry_after_seconds),
                    completed_blocks: Some(item.completed_blocks),
                    total_blocks: Some(item.total_blocks),
                    output_path: Some(item.output_path),
                },
            );
        }
        if let Ok(mut active) = active_tasks.lock() {
            active.remove(&task_id);
        }
    });
    active.insert(job_id, handle);
    Ok(())
}

#[tauri::command]
pub fn stop_full_translation_job(
    tasks: State<'_, TranslationTasks>,
    project_path: String,
    job_id: String,
    status: String,
) -> Result<(), String> {
    if !["paused", "cancelled"].contains(&status.as_str()) {
        return Err("translation_invalid_state".into());
    }
    translation::set_job_status(std::path::Path::new(&project_path), &job_id, &status, None)
        .map_err(|error| translation_error_text(&error))?;
    if let Some(handle) = tasks
        .0
        .lock()
        .map_err(|_| "translation_task_error")?
        .remove(&job_id)
    {
        handle.inner().abort();
    }
    Ok(())
}
