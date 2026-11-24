use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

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
        .manage(PrototypeTasks::default())
        .invoke_handler(tauri::generate_handler![
            prototype_ping,
            start_prototype_task,
            cancel_prototype_task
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
