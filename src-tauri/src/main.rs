use std::collections::HashMap;
use std::io::Read;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Emitter, Manager, State};
use tworkspace_core::dictionary::{
    self, DictionaryEntry, DictionaryImportReport, DictionaryTextMatch, DictionaryTextRange,
    GlobalDictionaryEntry,
};
use tworkspace_core::diff::{self as text_diff, TextChange};
use tworkspace_core::documents::{
    document_revision, import_project_document, list_project_entries, list_recovery_drafts,
    load_session, read_document, read_project_binary_document, remove_recovery_draft,
    save_project_export, save_recovery_draft, save_session, write_document, DocumentData,
    DocumentError, ImportedDocument, ProjectEntry, RecoveryDraft, WorkspaceSession,
};
use tworkspace_core::project::{
    FileSystemProjectRepository, ProjectError, ProjectRepository, ProjectSummary,
};
use tworkspace_core::settings::{
    load_global_settings, load_project_settings, save_global_settings, save_project_settings,
    GlobalSettings, ProjectSettings,
};
mod ai_commands;
mod history_commands;
mod secrets;
mod translation_commands;
use ai_commands::{
    ai_cache_clear, ai_key_delete, ai_key_set, ai_key_status, ai_test_connection,
    ai_validate_prompt, cancel_ai_translation, start_ai_proofreading, start_ai_translation,
    AiTasks,
};
use history_commands::{
    history_all_links, history_block_links, history_create_link, history_create_version,
    history_create_versions, history_delete_link, history_document_links, history_link_target,
    history_list_versions, history_pending_documents, history_rebuild_links,
    history_restore_version, history_sync_documents, history_update_block_link, history_verify,
};
use secrets::AiSecrets;
use translation_commands::{
    cancel_translation_task, create_full_translation_job, list_translation_jobs,
    start_full_translation_job, start_selected_translation, stop_full_translation_job,
    test_translation_connection, translate_cache_clear, TranslationTasks,
};

fn config_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_config_dir()
        .map_err(|_| "Unable to locate application settings directory".to_string())
}

#[tauri::command]
fn get_global_settings(app: AppHandle) -> Result<GlobalSettings, String> {
    load_global_settings(&config_dir(&app)?).map_err(|error| error.to_string())
}

#[tauri::command]
fn set_global_settings(app: AppHandle, settings: GlobalSettings) -> Result<(), String> {
    save_global_settings(&config_dir(&app)?, &settings).map_err(|error| error.to_string())
}

#[tauri::command]
fn diff_text(original: String, revised: String) -> Result<Vec<TextChange>, String> {
    text_diff::line_changes(&original, &revised).map_err(|error| error.to_string())
}

#[tauri::command]
fn get_project_settings(project_path: String) -> Result<ProjectSettings, String> {
    let project = FileSystemProjectRepository
        .open(std::path::Path::new(&project_path))
        .map_err(|_| "not_project".to_string())?;
    load_project_settings(&project.path).map_err(|error| error.to_string())
}

#[tauri::command]
fn set_project_settings(project_path: String, settings: ProjectSettings) -> Result<(), String> {
    let project = FileSystemProjectRepository
        .open(std::path::Path::new(&project_path))
        .map_err(|_| "not_project".to_string())?;
    save_project_settings(&project.path, &settings).map_err(|error| error.to_string())
}

fn remember_project(app: &AppHandle, summary: &ProjectSummary) {
    let Ok(dir) = config_dir(app) else { return };
    let Ok(mut settings) = load_global_settings(&dir) else {
        return;
    };
    settings.remember_project(summary.path.clone());
    let _ = save_global_settings(&dir, &settings);
}

#[tauri::command]
fn create_project(
    app: AppHandle,
    parent_path: String,
    name: String,
) -> Result<ProjectSummary, String> {
    let summary = FileSystemProjectRepository
        .create(std::path::Path::new(&parent_path), &name)
        .map_err(|error: ProjectError| error.to_string())?;
    remember_project(&app, &summary);
    Ok(summary)
}

#[tauri::command]
fn open_project(app: AppHandle, path: String) -> Result<ProjectSummary, String> {
    let summary = FileSystemProjectRepository
        .open(std::path::Path::new(&path))
        .map_err(|error: ProjectError| error.to_string())?;
    remember_project(&app, &summary);
    Ok(summary)
}

#[tauri::command]
fn list_project_documents(project_path: String) -> Result<Vec<ProjectEntry>, String> {
    list_project_entries(std::path::Path::new(&project_path)).map_err(|error| error.to_string())
}

#[tauri::command]
fn read_project_document(
    project_path: String,
    relative_path: String,
) -> Result<DocumentData, String> {
    read_document(std::path::Path::new(&project_path), &relative_path)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn read_project_binary(project_path: String, relative_path: String) -> Result<Response, String> {
    read_project_binary_document(std::path::Path::new(&project_path), &relative_path)
        .map(Response::new)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn import_project_file(
    project_path: String,
    source_path: String,
    target_name: Option<String>,
) -> Result<ImportedDocument, String> {
    import_project_document(
        std::path::Path::new(&project_path),
        std::path::Path::new(&source_path),
        target_name.as_deref(),
    )
    .map_err(|error| error.to_string())
}

#[tauri::command]
fn write_project_export(request: Request<'_>) -> Result<(), String> {
    let project_path = request_header(&request, "x-tworkspace-project")?;
    let relative_path = request_header(&request, "x-tworkspace-relative-path")?;
    let overwrite = request_header(&request, "x-tworkspace-overwrite")?;
    let overwrite = match overwrite.as_str() {
        "true" => true,
        "false" => false,
        _ => return Err("invalid_export_options".to_string()),
    };
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("binary_export_payload_required".to_string());
    };
    save_project_export(
        std::path::Path::new(&project_path),
        &relative_path,
        bytes,
        overwrite,
    )
    .map_err(|error| error.to_string())
}

fn request_header(request: &Request<'_>, name: &str) -> Result<String, String> {
    let value = request
        .headers()
        .get(name)
        .ok_or_else(|| "invalid_export_options".to_string())?
        .to_str()
        .map_err(|_| "invalid_export_options".to_string())?;
    percent_decode_header(value)
}

fn percent_decode_header(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).and_then(|value| hex_digit(*value));
            let low = bytes.get(index + 2).and_then(|value| hex_digit(*value));
            let (Some(high), Some(low)) = (high, low) else {
                return Err("invalid_export_options".to_string());
            };
            decoded.push((high << 4) | low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| "invalid_export_options".to_string())
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[tauri::command]
fn get_project_document_revision(
    project_path: String,
    relative_path: String,
) -> Result<u128, String> {
    document_revision(std::path::Path::new(&project_path), &relative_path)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn write_project_document(
    project_path: String,
    relative_path: String,
    expected_content: Option<String>,
    content: String,
) -> Result<DocumentData, String> {
    write_document(
        std::path::Path::new(&project_path),
        &relative_path,
        expected_content.as_deref(),
        &content,
    )
    .map_err(|error: DocumentError| error.to_string())
}

#[tauri::command]
fn get_workspace_session(project_path: String) -> Result<WorkspaceSession, String> {
    load_session(std::path::Path::new(&project_path)).map_err(|error| error.to_string())
}

#[tauri::command]
fn set_workspace_session(project_path: String, session: WorkspaceSession) -> Result<(), String> {
    save_session(std::path::Path::new(&project_path), &session).map_err(|error| error.to_string())
}

#[tauri::command]
fn get_recovery_drafts(project_path: String) -> Result<Vec<RecoveryDraft>, String> {
    list_recovery_drafts(std::path::Path::new(&project_path)).map_err(|error| error.to_string())
}

#[tauri::command]
fn set_recovery_draft(
    project_path: String,
    relative_path: String,
    content: String,
) -> Result<(), String> {
    save_recovery_draft(
        std::path::Path::new(&project_path),
        &relative_path,
        &content,
    )
    .map_err(|error| error.to_string())
}

#[tauri::command]
fn delete_recovery_draft(project_path: String, relative_path: String) -> Result<(), String> {
    remove_recovery_draft(std::path::Path::new(&project_path), &relative_path)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn list_dictionary_entries(
    project_path: String,
    query: String,
    source_language: Option<String>,
    target_language: Option<String>,
    tag: Option<String>,
) -> Result<Vec<DictionaryEntry>, String> {
    dictionary::list(
        std::path::Path::new(&project_path),
        &query,
        source_language.as_deref(),
        target_language.as_deref(),
        tag.as_deref(),
    )
    .map_err(|error| error.to_string())
}

#[tauri::command]
fn search_all_project_dictionaries(
    app: AppHandle,
    query: String,
    source_language: Option<String>,
    target_language: Option<String>,
    tag: Option<String>,
) -> Result<Vec<GlobalDictionaryEntry>, String> {
    let settings = load_global_settings(&config_dir(&app)?).map_err(|error| error.to_string())?;
    Ok(dictionary::search_projects(
        &settings.recent_projects,
        &query,
        source_language.as_deref(),
        target_language.as_deref(),
        tag.as_deref(),
    ))
}

#[tauri::command]
fn add_dictionary_entry(
    project_path: String,
    entry: DictionaryEntry,
) -> Result<DictionaryEntry, String> {
    dictionary::add(std::path::Path::new(&project_path), &entry).map_err(|error| error.to_string())
}

#[tauri::command]
fn update_dictionary_entry(
    project_path: String,
    entry: DictionaryEntry,
) -> Result<DictionaryEntry, String> {
    dictionary::update(std::path::Path::new(&project_path), &entry)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn delete_dictionary_entry(project_path: String, id: i64) -> Result<(), String> {
    dictionary::delete(std::path::Path::new(&project_path), id).map_err(|error| error.to_string())
}

#[tauri::command]
fn list_dictionary_tags(project_path: String) -> Result<Vec<String>, String> {
    dictionary::list_tags(std::path::Path::new(&project_path)).map_err(|error| error.to_string())
}

#[tauri::command]
fn get_dictionary_highlight_tags(project_path: String) -> Result<Vec<String>, String> {
    dictionary::get_highlight_tags(std::path::Path::new(&project_path))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn set_dictionary_highlight_tags(
    project_path: String,
    tags: Vec<String>,
) -> Result<Vec<String>, String> {
    dictionary::set_highlight_tags(std::path::Path::new(&project_path), &tags)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn find_dictionary_text_matches(
    project_path: String,
    ranges: Vec<DictionaryTextRange>,
) -> Result<Vec<DictionaryTextMatch>, String> {
    dictionary::find_text_matches(std::path::Path::new(&project_path), &ranges)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn import_dictionary(
    project_path: String,
    format: String,
    bytes: Vec<u8>,
) -> Result<DictionaryImportReport, String> {
    let project_path = std::path::Path::new(&project_path);
    match format.as_str() {
        "json" => dictionary::import_json(project_path, &bytes),
        "csv" => dictionary::import_csv(project_path, &bytes),
        _ => return Err("unsupported_dictionary_format".into()),
    }
    .map_err(|error| error.to_string())
}

#[tauri::command]
fn import_dictionary_file(
    project_path: String,
    source_path: String,
    format: String,
) -> Result<DictionaryImportReport, String> {
    let source = std::path::Path::new(&source_path);
    let metadata =
        std::fs::metadata(source).map_err(|_| "dictionary_import_io_error".to_string())?;
    if !metadata.is_file() || metadata.len() > 20 * 1024 * 1024 {
        return Err("dictionary_import_size_limit".into());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    std::fs::File::open(source)
        .map_err(|_| "dictionary_import_io_error".to_string())?
        .take(20 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "dictionary_import_io_error".to_string())?;
    if bytes.len() > 20 * 1024 * 1024 {
        return Err("dictionary_import_size_limit".into());
    }
    import_dictionary(project_path, format, bytes)
}

#[tauri::command]
fn save_dictionary_export(
    project_path: String,
    relative_path: String,
    format: String,
    overwrite: bool,
) -> Result<(), String> {
    let project = std::path::Path::new(&project_path);
    let bytes = match format.as_str() {
        "json" => dictionary::export_json(project),
        "csv" => dictionary::export_csv(project),
        _ => return Err("unsupported_dictionary_format".into()),
    }
    .map_err(|error| error.to_string())?;
    save_project_export(project, &relative_path, &bytes, overwrite)
        .map_err(|error| error.to_string())
}

#[derive(Default)]
struct PrototypeTasks(Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>);

fn run_prototype_work(
    cancelled: &AtomicBool,
    step_delay: Duration,
    mut report_progress: impl FnMut(u8),
) -> bool {
    for progress in 1..=20 {
        std::thread::sleep(step_delay);
        if cancelled.load(Ordering::Relaxed) {
            return false;
        }
        report_progress(progress);
    }
    true
}

#[tauri::command]
fn prototype_ping(message: String) -> Result<String, String> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err("Сообщение не должно быть пустым".to_string());
    }

    Ok(format!("Rust получил запрос: {trimmed}"))
}

#[tauri::command]
fn start_prototype_task(
    app: AppHandle,
    tasks: State<'_, PrototypeTasks>,
    task_id: String,
) -> Result<(), String> {
    if task_id.trim().is_empty() {
        return Err("Идентификатор задачи не должен быть пустым".to_string());
    }

    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut active = tasks
            .0
            .lock()
            .map_err(|_| "Не удалось получить состояние задач".to_string())?;
        if active.contains_key(&task_id) {
            return Err("Задача с таким идентификатором уже выполняется".to_string());
        }
        active.insert(task_id.clone(), Arc::clone(&cancelled));
    }

    let active_tasks = Arc::clone(&tasks.0);
    std::thread::spawn(move || {
        let complete = run_prototype_work(&cancelled, Duration::from_millis(150), |progress| {
            let _ = app.emit("prototype-task", format!("{task_id}|progress|{progress}"));
        });
        let outcome = if complete { "complete" } else { "cancelled" };
        let _ = app.emit("prototype-task", format!("{task_id}|{outcome}|"));
        if let Ok(mut active) = active_tasks.lock() {
            active.remove(&task_id);
        }
    });

    Ok(())
}

#[tauri::command]
fn cancel_prototype_task(tasks: State<'_, PrototypeTasks>, task_id: String) -> Result<(), String> {
    let active = tasks
        .0
        .lock()
        .map_err(|_| "Не удалось получить состояние задач".to_string())?;
    let cancellation = active
        .get(&task_id)
        .ok_or_else(|| "Активная задача не найдена".to_string())?;
    cancellation.store(true, Ordering::Relaxed);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(PrototypeTasks::default())
        .manage(TranslationTasks::default())
        .manage(AiTasks::default())
        .manage(AiSecrets::default())
        .invoke_handler(tauri::generate_handler![
            prototype_ping,
            start_prototype_task,
            cancel_prototype_task,
            start_selected_translation,
            cancel_translation_task,
            translate_cache_clear,
            test_translation_connection,
            list_translation_jobs,
            create_full_translation_job,
            start_full_translation_job,
            stop_full_translation_job,
            start_ai_translation,
            start_ai_proofreading,
            cancel_ai_translation,
            diff_text,
            history_sync_documents,
            history_list_versions,
            history_create_version,
            history_restore_version,
            history_pending_documents,
            history_create_versions,
            history_verify,
            history_document_links,
            history_all_links,
            history_create_link,
            history_delete_link,
            history_block_links,
            history_update_block_link,
            history_link_target,
            history_rebuild_links,
            ai_test_connection,
            ai_cache_clear,
            ai_key_set,
            ai_key_status,
            ai_key_delete,
            ai_validate_prompt,
            get_global_settings,
            set_global_settings,
            get_project_settings,
            set_project_settings,
            create_project,
            open_project,
            list_project_documents,
            read_project_document,
            read_project_binary,
            import_project_file,
            write_project_export,
            get_project_document_revision,
            write_project_document,
            get_workspace_session,
            set_workspace_session,
            get_recovery_drafts,
            set_recovery_draft,
            delete_recovery_draft,
            list_dictionary_entries,
            search_all_project_dictionaries,
            add_dictionary_entry,
            update_dictionary_entry,
            delete_dictionary_entry,
            list_dictionary_tags,
            get_dictionary_highlight_tags,
            set_dictionary_highlight_tags,
            find_dictionary_text_matches,
            import_dictionary,
            import_dictionary_file,
            save_dictionary_export
        ])
        .run(tauri::generate_context!())
        .expect("Ошибка запуска T Workspace prototype");
}

fn main() {
    run();
}

#[cfg(test)]
mod tests {
    use super::{percent_decode_header, prototype_ping, run_prototype_work};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;
    use std::time::Duration;

    fn read_http_request(stream: &mut TcpStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 2048];
        let mut expected = None;
        loop {
            let read = stream.read(&mut buffer).unwrap();
            if read == 0 {
                break;
            }
            bytes.extend_from_slice(&buffer[..read]);
            if expected.is_none() {
                if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
                    let body_length = headers
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:"))
                        .and_then(|value| value.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    expected = Some(end + 4 + body_length);
                }
            }
            if expected.is_some_and(|end| bytes.len() >= end) {
                break;
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn mock_response(stream: &mut TcpStream, body: &str) {
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        stream.flush().unwrap();
    }

    #[test]
    fn ping_returns_the_trimmed_message() {
        assert_eq!(
            prototype_ping("  prototype  ".to_string()),
            Ok("Rust получил запрос: prototype".to_string())
        );
    }

    #[test]
    fn ping_rejects_an_empty_message() {
        assert_eq!(
            prototype_ping("  ".to_string()),
            Err("Сообщение не должно быть пустым".to_string())
        );
    }

    #[test]
    fn percent_decodes_export_metadata_as_utf8() {
        assert_eq!(
            percent_decode_header("exports%2F%D0%BA%D0%BD%D0%B8%D0%B3%D0%B0.pdf").unwrap(),
            "exports/книга.pdf"
        );
        assert!(percent_decode_header("%GG").is_err());
    }

    #[test]
    fn background_work_reports_progress_without_cancellation() {
        let cancelled = AtomicBool::new(false);
        let mut steps = Vec::new();
        let complete = run_prototype_work(&cancelled, Duration::ZERO, |step| steps.push(step));

        assert!(complete);
        assert_eq!(steps.len(), 20);
        assert_eq!(steps.first(), Some(&1));
        assert_eq!(steps.last(), Some(&20));
    }

    #[test]
    fn background_work_stops_when_cancelled() {
        let cancelled = AtomicBool::new(true);
        let mut steps = Vec::new();
        let complete = run_prototype_work(&cancelled, Duration::ZERO, |step| steps.push(step));

        assert!(!complete);
        assert!(steps.is_empty());
    }

    #[test]
    fn libretranslate_compatible_provider_uses_languages_and_translate_endpoints() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (sender, receiver) = mpsc::channel();
        let server = std::thread::spawn(move || {
            for index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let request = read_http_request(&mut stream);
                sender.send(request.clone()).unwrap();
                if index == 0 {
                    assert!(request.starts_with("GET /languages "));
                    mock_response(
                        &mut stream,
                        r#"[{"code":"en","name":"English","targets":["ru"]},{"code":"ru","name":"Russian","targets":[]}]"#,
                    );
                } else {
                    assert!(request.starts_with("POST /translate "));
                    assert!(request.contains("test-local-api-key"));
                    mock_response(&mut stream, r#"{"translatedText":"Привет"}"#);
                }
            }
        });
        let base_url = format!("http://{address}");
        let result = tauri::async_runtime::block_on(async {
            let languages = tworkspace_core::translation::check_connection(
                tworkspace_core::translation::TranslationProviderId::LibreTranslate,
                "test-local-api-key",
                &base_url,
                5,
            )
            .await
            .unwrap();
            let translated = tworkspace_core::translation::translate(
                &tworkspace_core::translation::TranslationRequest {
                    provider: tworkspace_core::translation::TranslationProviderId::LibreTranslate,
                    source_language: "en".into(),
                    target_language: "ru".into(),
                    text: "Hello".into(),
                    api_key: "test-local-api-key".into(),
                    provider_url: base_url,
                    provider_config_id: "local-test".into(),
                    timeout_seconds: 5,
                    max_text_bytes: 1024,
                    force: false,
                },
            )
            .await
            .unwrap();
            (languages, translated)
        });
        assert_eq!(
            result
                .0
                .iter()
                .map(|language| language.code.as_str())
                .collect::<Vec<_>>(),
            vec!["en", "ru"]
        );
        assert_eq!(result.1, "Привет");
        let get_request = receiver.recv().unwrap();
        let post_request = receiver.recv().unwrap();
        assert!(!get_request.contains("test-local-api-key"));
        assert!(post_request.contains("\"source\":\"en\""));
        assert!(post_request.contains("\"target\":\"ru\""));
        server.join().unwrap();
    }
}
