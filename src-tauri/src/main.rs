use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tworkspace_core::documents::{
    document_revision, list_project_entries, list_recovery_drafts, load_session, read_document,
    remove_recovery_draft, save_recovery_draft, save_session, write_document, DocumentData,
    DocumentError, ProjectEntry, RecoveryDraft, WorkspaceSession,
};
use tworkspace_core::project::{
    FileSystemProjectRepository, ProjectError, ProjectRepository, ProjectSummary,
};
use tworkspace_core::settings::{load_global_settings, save_global_settings, GlobalSettings};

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
        .invoke_handler(tauri::generate_handler![
            prototype_ping,
            start_prototype_task,
            cancel_prototype_task,
            get_global_settings,
            set_global_settings,
            create_project,
            open_project,
            list_project_documents,
            read_project_document,
            get_project_document_revision,
            write_project_document,
            get_workspace_session,
            set_workspace_session,
            get_recovery_drafts,
            set_recovery_draft,
            delete_recovery_draft
        ])
        .run(tauri::generate_context!())
        .expect("Ошибка запуска T Workspace prototype");
}

fn main() {
    run();
}

#[cfg(test)]
mod tests {
    use super::{prototype_ping, run_prototype_work};
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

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
}
