use crate::project::{FileSystemProjectRepository, ProjectRepository};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

const SESSION_SCHEMA_VERSION: u32 = 1;
const MAX_PANELS: usize = 8;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum DocumentError {
    InvalidProject,
    InvalidPath,
    UnsupportedFormat,
    NotFound,
    InvalidUtf8,
    Conflict,
    AlreadyExists,
    ProjectLocked,
    InvalidSession,
    Io,
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidProject => "invalid_project",
            Self::InvalidPath => "invalid_path",
            Self::UnsupportedFormat => "unsupported_format",
            Self::NotFound => "document_not_found",
            Self::InvalidUtf8 => "invalid_utf8",
            Self::Conflict => "external_change_conflict",
            Self::AlreadyExists => "document_already_exists",
            Self::ProjectLocked => "project_write_locked",
            Self::InvalidSession => "invalid_session",
            Self::Io => "document_io_error",
        })
    }
}

impl std::error::Error for DocumentError {}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectEntry {
    pub relative_path: String,
    pub name: String,
    pub directory: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DocumentData {
    pub relative_path: String,
    pub content: String,
    pub modified_unix_ms: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkspaceSession {
    pub schema_version: u32,
    pub layout: serde_json::Value,
}

impl Default for WorkspaceSession {
    fn default() -> Self {
        Self {
            schema_version: SESSION_SCHEMA_VERSION,
            layout: serde_json::Value::Null,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecoveryDraft {
    pub relative_path: String,
    pub content: String,
    pub saved_unix_ms: u128,
}

pub fn list_project_entries(project_path: &Path) -> Result<Vec<ProjectEntry>, DocumentError> {
    let root = project_root(project_path)?;
    let mut entries = Vec::new();
    for folder in ["originals", "translations", "exports"] {
        let folder_path = root.join(folder);
        collect_entries(&root, &folder_path, &mut entries, 0)?;
    }
    entries.sort_by(|a, b| {
        a.relative_path
            .to_lowercase()
            .cmp(&b.relative_path.to_lowercase())
    });
    Ok(entries)
}

pub fn read_document(
    project_path: &Path,
    relative_path: &str,
) -> Result<DocumentData, DocumentError> {
    let root = project_root(project_path)?;
    let path = resolve_document_path(&root, relative_path, false)?;
    let bytes = fs::read(&path).map_err(map_io)?;
    let content = String::from_utf8(bytes).map_err(|_| DocumentError::InvalidUtf8)?;
    let modified_unix_ms = modified_unix_ms(&path)?;
    Ok(DocumentData {
        relative_path: relative_path.to_owned(),
        content,
        modified_unix_ms,
    })
}

pub fn document_revision(project_path: &Path, relative_path: &str) -> Result<u128, DocumentError> {
    let root = project_root(project_path)?;
    let path = resolve_document_path(&root, relative_path, false)?;
    modified_unix_ms(&path)
}

pub fn write_document(
    project_path: &Path,
    relative_path: &str,
    expected_content: Option<&str>,
    content: &str,
) -> Result<DocumentData, DocumentError> {
    let root = project_root(project_path)?;
    let path = resolve_document_path(&root, relative_path, true)?;
    let lock = project_write_lock(&root)?;
    let actual = match fs::read(&path) {
        Ok(bytes) => Some(String::from_utf8(bytes).map_err(|_| DocumentError::InvalidUtf8)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(_) => return Err(DocumentError::Io),
    };
    if actual.as_deref() != expected_content {
        drop(lock);
        return Err(if expected_content.is_none() && actual.is_some() {
            DocumentError::AlreadyExists
        } else {
            DocumentError::Conflict
        });
    }
    atomic_write_checked(
        &path,
        content.as_bytes(),
        expected_content.map(str::as_bytes),
    )?;
    drop(lock);
    let modified_unix_ms = modified_unix_ms(&path)?;
    Ok(DocumentData {
        relative_path: relative_path.to_owned(),
        content: content.to_owned(),
        modified_unix_ms,
    })
}

pub fn load_session(project_path: &Path) -> Result<WorkspaceSession, DocumentError> {
    let root = project_root(project_path)?;
    let path = workspace_file(&root, "session.json")?;
    match fs::read(path) {
        Ok(bytes) => {
            let session: WorkspaceSession =
                serde_json::from_slice(&bytes).map_err(|_| DocumentError::InvalidSession)?;
            validate_session(&session)?;
            Ok(session)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(WorkspaceSession::default()),
        Err(_) => Err(DocumentError::Io),
    }
}

pub fn save_session(project_path: &Path, session: &WorkspaceSession) -> Result<(), DocumentError> {
    validate_session(session)?;
    let root = project_root(project_path)?;
    let path = workspace_file(&root, "session.json")?;
    let bytes = serde_json::to_vec_pretty(session).map_err(|_| DocumentError::InvalidSession)?;
    if bytes.len() > 5 * 1024 * 1024 {
        return Err(DocumentError::InvalidSession);
    }
    atomic_write(&path, &bytes)
}

pub fn list_recovery_drafts(project_path: &Path) -> Result<Vec<RecoveryDraft>, DocumentError> {
    let root = project_root(project_path)?;
    let directory = recovery_directory(&root, false)?;
    let read_dir = match fs::read_dir(directory) {
        Ok(read_dir) => read_dir,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(DocumentError::Io),
    };
    let mut drafts = Vec::new();
    for entry in read_dir {
        let entry = entry.map_err(|_| DocumentError::Io)?;
        if !entry.file_type().map_err(|_| DocumentError::Io)?.is_file()
            || entry.path().extension().and_then(|ext| ext.to_str()) != Some("json")
        {
            continue;
        }
        let bytes = fs::read(entry.path()).map_err(|_| DocumentError::Io)?;
        let draft: RecoveryDraft =
            serde_json::from_slice(&bytes).map_err(|_| DocumentError::InvalidSession)?;
        validate_relative_document_path(&draft.relative_path)?;
        drafts.push(draft);
    }
    drafts.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(drafts)
}

pub fn save_recovery_draft(
    project_path: &Path,
    relative_path: &str,
    content: &str,
) -> Result<(), DocumentError> {
    validate_relative_document_path(relative_path)?;
    let root = project_root(project_path)?;
    let directory = recovery_directory(&root, true)?;
    let filename = format!("{}.json", encode_path(relative_path));
    let path = directory.join(filename);
    let draft = RecoveryDraft {
        relative_path: relative_path.to_owned(),
        content: content.to_owned(),
        saved_unix_ms: now_unix_ms(),
    };
    let bytes = serde_json::to_vec(&draft).map_err(|_| DocumentError::Io)?;
    atomic_write(&path, &bytes)
}

pub fn remove_recovery_draft(
    project_path: &Path,
    relative_path: &str,
) -> Result<(), DocumentError> {
    validate_relative_document_path(relative_path)?;
    let root = project_root(project_path)?;
    let directory = recovery_directory(&root, false)?;
    let path = directory.join(format!("{}.json", encode_path(relative_path)));
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(DocumentError::Io),
    }
}

fn project_root(path: &Path) -> Result<PathBuf, DocumentError> {
    FileSystemProjectRepository
        .open(path)
        .map(|summary| summary.path)
        .map_err(|_| DocumentError::InvalidProject)
}

fn validate_relative_document_path(path: &str) -> Result<PathBuf, DocumentError> {
    if path.is_empty() || path.contains('\\') || path.starts_with('/') {
        return Err(DocumentError::InvalidPath);
    }
    let segments = path.split('/').collect::<Vec<_>>();
    if segments.iter().any(|segment| {
        segment.is_empty()
            || segment.ends_with(['.', ' '])
            || segment.chars().any(|character| {
                character.is_control()
                    || matches!(character, '<' | '>' | ':' | '"' | '|' | '?' | '*')
            })
    }) {
        return Err(DocumentError::InvalidPath);
    }
    if segments.iter().skip(1).any(|segment| {
        let stem = segment
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        matches!(
            stem.as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
    }) {
        return Err(DocumentError::InvalidPath);
    }
    let parsed = Path::new(path);
    let mut components = parsed.components();
    if !matches!(components.next(), Some(Component::Normal(_)))
        || components
            .clone()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(DocumentError::InvalidPath);
    }
    let allowed_root = parsed
        .components()
        .next()
        .and_then(|component| component.as_os_str().to_str())
        .is_some_and(|part| matches!(part, "originals" | "translations" | "exports"));
    if !allowed_root {
        return Err(DocumentError::InvalidPath);
    }
    let extension = parsed
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "md" | "markdown" | "txt") {
        return Err(DocumentError::UnsupportedFormat);
    }
    Ok(parsed.to_path_buf())
}

fn resolve_document_path(
    root: &Path,
    relative: &str,
    allow_missing_file: bool,
) -> Result<PathBuf, DocumentError> {
    let relative = validate_relative_document_path(relative)?;
    let candidate = root.join(relative);
    let parent = candidate.parent().ok_or(DocumentError::InvalidPath)?;
    let canonical_parent = fs::canonicalize(parent).map_err(map_io)?;
    if !canonical_parent.starts_with(root) {
        return Err(DocumentError::InvalidPath);
    }
    match fs::symlink_metadata(&candidate) {
        Ok(metadata) => {
            if !metadata.file_type().is_file() {
                return Err(DocumentError::InvalidPath);
            }
            let canonical = fs::canonicalize(&candidate).map_err(map_io)?;
            if !canonical.starts_with(root) || !canonical.is_file() {
                return Err(DocumentError::InvalidPath);
            }
            Ok(canonical)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound && allow_missing_file => {
            Ok(candidate)
        }
        Err(error) => Err(map_io(error)),
    }
}

fn collect_entries(
    root: &Path,
    directory: &Path,
    entries: &mut Vec<ProjectEntry>,
    depth: usize,
) -> Result<(), DocumentError> {
    if depth > 32 {
        return Ok(());
    }
    let directory = fs::canonicalize(directory).map_err(map_io)?;
    if !directory.starts_with(root) {
        return Err(DocumentError::InvalidPath);
    }
    let read_dir = fs::read_dir(&directory).map_err(map_io)?;
    for entry in read_dir {
        let entry = entry.map_err(|_| DocumentError::Io)?;
        let kind = entry.file_type().map_err(|_| DocumentError::Io)?;
        if kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .map_err(|_| DocumentError::InvalidPath)?
            .to_str()
            .ok_or(DocumentError::InvalidPath)?
            .replace('\\', "/");
        if kind.is_dir() {
            entries.push(ProjectEntry {
                relative_path: relative,
                name: entry.file_name().to_string_lossy().into_owned(),
                directory: true,
            });
            collect_entries(root, &path, entries, depth + 1)?;
        } else if kind.is_file() {
            entries.push(ProjectEntry {
                relative_path: relative,
                name: entry.file_name().to_string_lossy().into_owned(),
                directory: false,
            });
        }
    }
    Ok(())
}

fn workspace_file(root: &Path, name: &str) -> Result<PathBuf, DocumentError> {
    let directory = fs::canonicalize(root.join(".workspace")).map_err(map_io)?;
    if !directory.starts_with(root) {
        return Err(DocumentError::InvalidPath);
    }
    let path = directory.join(name);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.file_type().is_file() => Err(DocumentError::InvalidPath),
        Ok(_) if !fs::canonicalize(&path).is_ok_and(|canonical| canonical.starts_with(root)) => {
            Err(DocumentError::InvalidPath)
        }
        Ok(_) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path),
        Err(_) => Err(DocumentError::Io),
    }
}

fn recovery_directory(root: &Path, create: bool) -> Result<PathBuf, DocumentError> {
    let workspace = fs::canonicalize(root.join(".workspace")).map_err(map_io)?;
    if !workspace.starts_with(root) {
        return Err(DocumentError::InvalidPath);
    }
    let path = workspace.join("recovery");
    if create {
        fs::create_dir_all(&path).map_err(map_io)?;
    }
    if !path.exists() {
        return Ok(path);
    }
    let canonical = fs::canonicalize(&path).map_err(map_io)?;
    if !canonical.starts_with(root) {
        return Err(DocumentError::InvalidPath);
    }
    Ok(canonical)
}

fn project_write_lock(root: &Path) -> Result<File, DocumentError> {
    let path = workspace_file(root, "write.lock")?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(map_io)?;
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => DocumentError::ProjectLocked,
        std::fs::TryLockError::Error(_) => DocumentError::Io,
    })?;
    Ok(file)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), DocumentError> {
    atomic_write_inner(path, bytes, None)
}

fn atomic_write_checked(
    path: &Path,
    bytes: &[u8],
    expected_content: Option<&[u8]>,
) -> Result<(), DocumentError> {
    atomic_write_inner(path, bytes, Some(expected_content))
}

fn atomic_write_inner(
    path: &Path,
    bytes: &[u8],
    expected_content: Option<Option<&[u8]>>,
) -> Result<(), DocumentError> {
    let parent = path.parent().ok_or(DocumentError::InvalidPath)?;
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(".tworkspace-{}-{sequence}.tmp", std::process::id()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)
            .map_err(map_io)?;
        file.write_all(bytes).map_err(map_io)?;
        file.sync_all().map_err(map_io)?;
        drop(file);
        if let Some(expected) = expected_content {
            let actual = match fs::read(path) {
                Ok(current) => Some(current),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(_) => return Err(DocumentError::Io),
            };
            if actual.as_deref() != expected {
                return Err(if expected.is_none() && actual.is_some() {
                    DocumentError::AlreadyExists
                } else {
                    DocumentError::Conflict
                });
            }
        }
        replace_file(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(windows)]
fn replace_file(source: &Path, target: &Path) -> Result<(), DocumentError> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "Kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }

    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let succeeded = unsafe {
        MoveFileExW(
            source.as_ptr(),
            target.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if succeeded == 0 {
        Err(DocumentError::Io)
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_file(source: &Path, target: &Path) -> Result<(), DocumentError> {
    fs::rename(source, target).map_err(map_io)
}

fn modified_unix_ms(path: &Path) -> Result<u128, DocumentError> {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .map_err(map_io)?
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .map_err(|_| DocumentError::Io)
}

fn now_unix_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn encode_path(path: &str) -> String {
    path.as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn validate_session(session: &WorkspaceSession) -> Result<(), DocumentError> {
    if session.schema_version != SESSION_SCHEMA_VERSION {
        return Err(DocumentError::InvalidSession);
    }
    if session.layout.is_null() {
        return Ok(());
    }
    let layout = session
        .layout
        .as_object()
        .ok_or(DocumentError::InvalidSession)?;
    let panels = layout
        .get("panels")
        .and_then(serde_json::Value::as_object)
        .ok_or(DocumentError::InvalidSession)?;
    if panels.len() > MAX_PANELS {
        return Err(DocumentError::InvalidSession);
    }
    for panel in panels.values() {
        if let Some(path) = panel
            .get("params")
            .and_then(|params| params.get("relativePath"))
            .and_then(serde_json::Value::as_str)
        {
            validate_relative_document_path(path)?;
        }
    }
    Ok(())
}

fn map_io(error: io::Error) -> DocumentError {
    match error.kind() {
        io::ErrorKind::NotFound => DocumentError::NotFound,
        _ => DocumentError::Io,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{FileSystemProjectRepository, ProjectRepository};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestProject(PathBuf);

    impl TestProject {
        fn new() -> Self {
            let id = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let parent = std::env::temp_dir().join(format!("tworkspace-doc-test-{id}"));
            fs::create_dir(&parent).unwrap();
            let summary = FileSystemProjectRepository.create(&parent, "Book").unwrap();
            fs::create_dir_all(summary.path.join("translations").join("chapters")).unwrap();
            Self(summary.path)
        }
    }

    impl Drop for TestProject {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    #[test]
    fn writes_reads_and_refuses_external_conflicts() {
        let project = TestProject::new();
        let path = "translations/chapters/one.md";
        let saved = write_document(&project.0, path, None, "first").unwrap();
        assert_eq!(read_document(&project.0, path).unwrap().content, "first");
        assert!(matches!(
            write_document(&project.0, path, Some("stale"), "overwrite"),
            Err(DocumentError::Conflict)
        ));
        assert!(matches!(
            write_document(&project.0, path, None, "duplicate"),
            Err(DocumentError::AlreadyExists)
        ));
        write_document(&project.0, path, Some(&saved.content), "second").unwrap();
        assert_eq!(read_document(&project.0, path).unwrap().content, "second");
    }

    #[test]
    fn rejects_traversal_and_unsupported_files() {
        assert!(matches!(
            validate_relative_document_path("translations/../../outside.md"),
            Err(DocumentError::InvalidPath)
        ));
        assert!(matches!(
            validate_relative_document_path("translations/image.png"),
            Err(DocumentError::UnsupportedFormat)
        ));
    }

    #[test]
    fn keeps_recovery_drafts_separate_and_removable() {
        let project = TestProject::new();
        save_recovery_draft(&project.0, "translations/draft.md", "unsaved").unwrap();
        let drafts = list_recovery_drafts(&project.0).unwrap();
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].content, "unsaved");
        remove_recovery_draft(&project.0, "translations/draft.md").unwrap();
        assert!(list_recovery_drafts(&project.0).unwrap().is_empty());
    }

    #[test]
    fn persists_layout_only_for_supported_project_documents() {
        let project = TestProject::new();
        let session = WorkspaceSession {
            schema_version: SESSION_SCHEMA_VERSION,
            layout: serde_json::json!({
                "panels": {
                    "translation": {"params": {"relativePath": "translations/draft.md", "mode": "edit"}}
                }
            }),
        };
        save_session(&project.0, &session).unwrap();
        assert_eq!(load_session(&project.0).unwrap(), session);
    }

    #[test]
    fn write_lock_prevents_a_second_writer() {
        let project = TestProject::new();
        let lock = project_write_lock(&project.0).unwrap();
        assert!(matches!(
            write_document(&project.0, "translations/chapters/locked.md", None, "text"),
            Err(DocumentError::ProjectLocked)
        ));
        drop(lock);
    }
}
