use std::path::Path;
use tworkspace_core::history::{
    self, BlockLink, DocumentLink, DocumentRecord, LinkTarget, PendingHistoryDocument,
    RestoreResult, VersionSummary,
};

fn history_error(error: history::HistoryError) -> String {
    error.to_string()
}

#[tauri::command]
pub fn history_sync_documents(project_path: String) -> Result<Vec<DocumentRecord>, String> {
    history::sync_documents(Path::new(&project_path)).map_err(history_error)
}

#[tauri::command]
pub fn history_list_versions(
    project_path: String,
    relative_path: String,
) -> Result<Vec<VersionSummary>, String> {
    history::list_versions(Path::new(&project_path), &relative_path).map_err(history_error)
}

#[tauri::command]
pub fn history_create_version(
    project_path: String,
    relative_path: String,
    comment: String,
    prune_oldest: bool,
) -> Result<VersionSummary, String> {
    history::create_version_with_options(
        Path::new(&project_path),
        &relative_path,
        &comment,
        prune_oldest,
    )
    .map_err(history_error)
}

#[tauri::command]
pub fn history_restore_version(
    project_path: String,
    relative_path: String,
    version_id: String,
) -> Result<RestoreResult, String> {
    history::restore_version(Path::new(&project_path), &relative_path, &version_id)
        .map_err(history_error)
}

#[tauri::command]
pub fn history_pending_documents(
    project_path: String,
) -> Result<Vec<PendingHistoryDocument>, String> {
    history::pending_documents(Path::new(&project_path)).map_err(history_error)
}

#[tauri::command]
pub fn history_create_versions(
    project_path: String,
    relative_paths: Vec<String>,
    comment: String,
    prune_oldest: bool,
) -> Result<usize, String> {
    history::create_versions(
        Path::new(&project_path),
        &relative_paths,
        &comment,
        prune_oldest,
    )
    .map_err(history_error)
}

#[tauri::command]
pub fn history_verify(project_path: String, relative_path: String) -> Result<bool, String> {
    history::verify_history(Path::new(&project_path), &relative_path).map_err(history_error)
}

#[tauri::command]
pub fn history_document_links(
    project_path: String,
    relative_path: String,
) -> Result<Vec<DocumentLink>, String> {
    history::document_links(Path::new(&project_path), &relative_path).map_err(history_error)
}

#[tauri::command]
pub fn history_all_links(project_path: String) -> Result<Vec<DocumentLink>, String> {
    history::all_document_links(Path::new(&project_path)).map_err(history_error)
}

#[tauri::command]
pub fn history_create_link(
    project_path: String,
    source_path: String,
    target_path: String,
) -> Result<DocumentLink, String> {
    history::create_document_link(Path::new(&project_path), &source_path, &target_path)
        .map_err(history_error)
}

#[tauri::command]
pub fn history_delete_link(project_path: String, link_id: String) -> Result<(), String> {
    history::delete_document_link(Path::new(&project_path), &link_id).map_err(history_error)
}

#[tauri::command]
pub fn history_block_links(
    project_path: String,
    link_id: String,
) -> Result<Vec<BlockLink>, String> {
    history::block_links(Path::new(&project_path), &link_id).map_err(history_error)
}

#[tauri::command]
pub fn history_update_block_link(
    project_path: String,
    block_id: i64,
    target_start: usize,
    target_end: usize,
) -> Result<BlockLink, String> {
    history::update_block_link(Path::new(&project_path), block_id, target_start, target_end)
        .map_err(history_error)
}

#[tauri::command]
pub fn history_link_target(
    project_path: String,
    relative_path: String,
    position: usize,
) -> Result<Option<LinkTarget>, String> {
    history::link_target_at(Path::new(&project_path), &relative_path, position)
        .map_err(history_error)
}

#[tauri::command]
pub fn history_rebuild_links(
    project_path: String,
    link_id: String,
) -> Result<Vec<BlockLink>, String> {
    history::rebuild_block_links(Path::new(&project_path), &link_id).map_err(history_error)
}
