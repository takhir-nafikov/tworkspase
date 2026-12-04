use crate::diff::{self, TextChange};
use crate::documents;
use crate::project::{FileSystemProjectRepository, ProjectRepository};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const DB_RELATIVE_PATH: &str = ".workspace/history.sqlite";
const SCHEMA_VERSION: i64 = 2;
const MAX_COMMENT_CHARS: usize = 2_000;
pub const MAX_VERSIONS_PER_DOCUMENT: i64 = 50;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DocumentRecord {
    pub id: String,
    pub relative_path: String,
    pub status: String,
    pub created_unix_ms: i64,
    pub updated_unix_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VersionSummary {
    pub id: String,
    pub document_id: String,
    pub parent_id: Option<String>,
    pub comment: String,
    pub created_unix_ms: i64,
    pub content_hash: String,
    pub is_base: bool,
    pub changes: Vec<TextChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PendingHistoryDocument {
    pub relative_path: String,
    pub document_id: String,
    pub added: usize,
    pub removed: usize,
    pub at_limit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestoreResult {
    pub content: String,
    pub changed: bool,
    pub safety_version_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DocumentLink {
    pub id: String,
    pub source_document_id: String,
    pub target_document_id: String,
    pub source_path: String,
    pub target_path: String,
    pub created_unix_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BlockLink {
    pub id: i64,
    pub link_id: String,
    pub source_start: usize,
    pub source_end: usize,
    pub target_start: usize,
    pub target_end: usize,
    pub confidence: f64,
    pub origin: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinkTarget {
    pub target_path: String,
    pub target_start: usize,
    pub target_end: usize,
    pub confidence: f64,
    pub origin: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum HistoryExitPolicy {
    #[default]
    Ask,
    Always,
    Never,
}

#[derive(Debug)]
pub enum HistoryError {
    InvalidProject,
    InvalidDocument,
    TextRequired,
    Io,
    Sql(rusqlite::Error),
    Json(serde_json::Error),
    Diff(diff::DiffError),
    EmptyDiff,
    Conflict,
    InvalidVersion,
    ChainCorrupt,
    LinkSelf,
    LinkExists,
    LinkMissing,
    VersionLimit,
    UnsupportedSchema,
}

impl fmt::Display for HistoryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProject => formatter.write_str("invalid_project"),
            Self::InvalidDocument => formatter.write_str("history_invalid_document"),
            Self::TextRequired => formatter.write_str("history_text_required"),
            Self::Io => formatter.write_str("history_io_error"),
            Self::Sql(error) => write!(formatter, "history_database_error:{error}"),
            Self::Json(error) => write!(formatter, "history_json_error:{error}"),
            Self::Diff(error) => formatter.write_str(error.code),
            Self::EmptyDiff => formatter.write_str("history_empty_diff"),
            Self::Conflict => formatter.write_str("history_conflict"),
            Self::InvalidVersion => formatter.write_str("history_invalid_version"),
            Self::ChainCorrupt => formatter.write_str("history_chain_corrupt"),
            Self::LinkSelf => formatter.write_str("history_link_self"),
            Self::LinkExists => formatter.write_str("history_link_exists"),
            Self::LinkMissing => formatter.write_str("history_link_missing"),
            Self::VersionLimit => formatter.write_str("history_version_limit"),
            Self::UnsupportedSchema => formatter.write_str("history_schema_unsupported"),
        }
    }
}

impl std::error::Error for HistoryError {}

impl From<rusqlite::Error> for HistoryError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

impl From<serde_json::Error> for HistoryError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<diff::DiffError> for HistoryError {
    fn from(error: diff::DiffError) -> Self {
        Self::Diff(error)
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

fn content_hash(content: &str) -> String {
    Sha256::digest(content.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn is_text_document(relative_path: &str) -> bool {
    let lower = relative_path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".txt")
}

fn is_history_document(relative_path: &str) -> bool {
    relative_path.starts_with("translations/") && is_text_document(relative_path)
}

fn database_path(project_path: &Path) -> Result<PathBuf, HistoryError> {
    let project = FileSystemProjectRepository
        .open(project_path)
        .map_err(|_| HistoryError::InvalidProject)?;
    let folder = project.path.join(".workspace");
    if !folder.is_dir()
        || !folder
            .canonicalize()
            .map_err(|_| HistoryError::InvalidProject)?
            .starts_with(&project.path)
    {
        return Err(HistoryError::InvalidProject);
    }
    let database = project.path.join(DB_RELATIVE_PATH);
    if fs::symlink_metadata(&database).is_ok_and(|metadata| !metadata.file_type().is_file()) {
        return Err(HistoryError::InvalidProject);
    }
    Ok(database)
}

fn open(project_path: &Path) -> Result<Connection, HistoryError> {
    let mut connection =
        Connection::open(database_path(project_path)?).map_err(|_| HistoryError::Io)?;
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(|_| HistoryError::Io)?;
    connection
        .pragma_update(None, "foreign_keys", "ON")
        .map_err(|_| HistoryError::Io)?;
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .map_err(|_| HistoryError::Io)?;
    migrate(&mut connection)?;
    Ok(connection)
}

fn migrate(connection: &mut Connection) -> Result<(), HistoryError> {
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|_| HistoryError::Io)?;
    if version > SCHEMA_VERSION {
        return Err(HistoryError::UnsupportedSchema);
    }
    if version == 1 {
        connection
            .execute_batch(
                "ALTER TABLE documents DROP COLUMN content_hash; PRAGMA user_version = 2;",
            )
            .map_err(|_| HistoryError::Io)?;
    } else if version == 0 {
        connection
            .execute_batch(
                "CREATE TABLE documents (\
id TEXT PRIMARY KEY, relative_path TEXT NOT NULL UNIQUE, status TEXT NOT NULL DEFAULT 'present', created_unix_ms INTEGER NOT NULL, updated_unix_ms INTEGER NOT NULL);\
CREATE TABLE document_versions (\
sequence INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE, document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE, parent_id TEXT REFERENCES document_versions(id), base_content TEXT, diff_json TEXT NOT NULL, content_hash TEXT NOT NULL, comment TEXT NOT NULL DEFAULT '', created_unix_ms INTEGER NOT NULL);\
CREATE INDEX document_versions_document ON document_versions(document_id, sequence DESC);\
CREATE TABLE document_links (\
id TEXT PRIMARY KEY, source_document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE, target_document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE, created_unix_ms INTEGER NOT NULL, UNIQUE(source_document_id, target_document_id));\
CREATE TABLE block_links (\
id INTEGER PRIMARY KEY AUTOINCREMENT, link_id TEXT NOT NULL REFERENCES document_links(id) ON DELETE CASCADE, source_start INTEGER NOT NULL, source_end INTEGER NOT NULL, target_start INTEGER NOT NULL, target_end INTEGER NOT NULL, confidence REAL NOT NULL, origin TEXT NOT NULL, created_unix_ms INTEGER NOT NULL);\
CREATE INDEX block_links_link ON block_links(link_id, source_start);\
PRAGMA user_version = 2;",
            )
            .map_err(|_| HistoryError::Io)?;
    }
    Ok(())
}

fn document_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<DocumentRecord> {
    Ok(DocumentRecord {
        id: row.get(0)?,
        relative_path: row.get(1)?,
        status: row.get(2)?,
        created_unix_ms: row.get(3)?,
        updated_unix_ms: row.get(4)?,
    })
}

const DOCUMENT_FIELDS: &str = "id, relative_path, status, created_unix_ms, updated_unix_ms";

pub fn sync_documents(project_path: &Path) -> Result<Vec<DocumentRecord>, HistoryError> {
    let entries =
        documents::list_project_entries(project_path).map_err(|_| HistoryError::InvalidProject)?;
    let present = entries
        .into_iter()
        .filter(|entry| {
            !entry.directory
                && (entry.relative_path.starts_with("originals/")
                    || entry.relative_path.starts_with("translations/"))
        })
        .map(|entry| entry.relative_path)
        .collect::<HashSet<_>>();
    let mut connection = open(project_path)?;
    let transaction = connection.transaction().map_err(|_| HistoryError::Io)?;
    let now = now_ms();
    let existing = {
        let mut statement = transaction
            .prepare("SELECT id, relative_path FROM documents")
            .map_err(|_| HistoryError::Io)?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|_| HistoryError::Io)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|_| HistoryError::Io)?
    };
    for (_, path) in existing {
        if !present.contains(&path) {
            transaction
                .execute(
                    "UPDATE documents SET status='missing', updated_unix_ms=?1 WHERE relative_path=?2",
                    params![now, path],
                )
                .map_err(|_| HistoryError::Io)?;
        }
    }
    for path in &present {
        let existing_id: Option<String> = transaction
            .query_row(
                "SELECT id FROM documents WHERE relative_path=?1",
                [path],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| HistoryError::Io)?;
        if let Some(id) = existing_id {
            transaction
                .execute(
                    "UPDATE documents SET status='present', updated_unix_ms=?2 WHERE id=?1",
                    params![id, now],
                )
                .map_err(|_| HistoryError::Io)?;
        } else {
            transaction
                .execute(
                    "INSERT INTO documents(id, relative_path, status, created_unix_ms, updated_unix_ms) VALUES (?1, ?2, 'present', ?3, ?3)",
                    params![Uuid::new_v4().to_string(), path, now],
                )
                .map_err(|_| HistoryError::Io)?;
        }
    }
    transaction.commit().map_err(|_| HistoryError::Io)?;
    let connection = open(project_path)?;
    let mut statement = connection
        .prepare(&format!(
            "SELECT {DOCUMENT_FIELDS} FROM documents ORDER BY relative_path"
        ))
        .map_err(|_| HistoryError::Io)?;
    let rows = statement
        .query_map([], document_record)
        .map_err(|_| HistoryError::Io)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|_| HistoryError::Io)
}

pub fn document_for_path(
    project_path: &Path,
    relative_path: &str,
) -> Result<DocumentRecord, HistoryError> {
    sync_documents(project_path)?;
    let connection = open(project_path)?;
    connection
        .query_row(
            &format!("SELECT {DOCUMENT_FIELDS} FROM documents WHERE relative_path=?1"),
            [relative_path],
            document_record,
        )
        .optional()
        .map_err(|_| HistoryError::Io)?
        .ok_or(HistoryError::InvalidDocument)
}

struct VersionRow {
    id: String,
    document_id: String,
    parent_id: Option<String>,
    base_content: Option<String>,
    diff_json: String,
    content_hash: String,
    comment: String,
    created_unix_ms: i64,
}

fn version_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<VersionRow> {
    Ok(VersionRow {
        id: row.get(0)?,
        document_id: row.get(1)?,
        parent_id: row.get(2)?,
        base_content: row.get(3)?,
        diff_json: row.get(4)?,
        content_hash: row.get(5)?,
        comment: row.get(6)?,
        created_unix_ms: row.get(7)?,
    })
}

fn latest_version(
    connection: &Connection,
    document_id: &str,
) -> Result<Option<VersionRow>, HistoryError> {
    connection
        .query_row(
            "SELECT id, document_id, parent_id, base_content, diff_json, content_hash, comment, created_unix_ms FROM document_versions WHERE document_id=?1 ORDER BY sequence DESC LIMIT 1",
            [document_id],
            version_row,
        )
        .optional()
        .map_err(|_| HistoryError::Io)
}

fn version_by_id(connection: &Connection, version_id: &str) -> Result<VersionRow, HistoryError> {
    connection
        .query_row(
            "SELECT id, document_id, parent_id, base_content, diff_json, content_hash, comment, created_unix_ms FROM document_versions WHERE id=?1",
            [version_id],
            version_row,
        )
        .optional()
        .map_err(|_| HistoryError::Io)?
        .ok_or(HistoryError::InvalidVersion)
}

fn load_content(connection: &Connection, version_id: &str) -> Result<String, HistoryError> {
    let mut current = version_id.to_string();
    let mut visited = HashSet::new();
    // Rows newer than the checkpoint, newest first. A checkpoint version stores
    // its full content in base_content; older history is never walked past it.
    let mut diffs = Vec::new();
    let checkpoint = loop {
        if !visited.insert(current.clone()) {
            return Err(HistoryError::ChainCorrupt);
        }
        let row = version_by_id(connection, &current)?;
        if row.base_content.is_some() {
            break row;
        }
        let Some(parent) = row.parent_id.clone() else {
            return Err(HistoryError::ChainCorrupt);
        };
        diffs.push(row);
        if diffs.len() > 100_000 {
            return Err(HistoryError::ChainCorrupt);
        }
        current = parent;
    };
    let mut content = checkpoint
        .base_content
        .clone()
        .ok_or(HistoryError::ChainCorrupt)?;
    if content_hash(&content) != checkpoint.content_hash {
        return Err(HistoryError::ChainCorrupt);
    }
    for row in diffs.iter().rev() {
        let changes: Vec<TextChange> =
            serde_json::from_str(&row.diff_json).map_err(|_| HistoryError::ChainCorrupt)?;
        content = diff::apply_all(&content, &changes).ok_or(HistoryError::ChainCorrupt)?;
        if content_hash(&content) != row.content_hash {
            return Err(HistoryError::ChainCorrupt);
        }
    }
    Ok(content)
}

fn version_summary(row: VersionRow) -> Result<VersionSummary, HistoryError> {
    let changes = if row.parent_id.is_some() {
        serde_json::from_str(&row.diff_json)?
    } else {
        Vec::new()
    };
    Ok(VersionSummary {
        id: row.id,
        document_id: row.document_id,
        is_base: row.parent_id.is_none(),
        parent_id: row.parent_id,
        comment: row.comment,
        created_unix_ms: row.created_unix_ms,
        content_hash: row.content_hash,
        changes,
    })
}

fn version_count(connection: &Connection, document_id: &str) -> Result<i64, HistoryError> {
    connection
        .query_row(
            "SELECT COUNT(*) FROM document_versions WHERE document_id=?1",
            [document_id],
            |row| row.get(0),
        )
        .map_err(|_| HistoryError::Io)
}

fn prune_oldest_version(connection: &Connection, document_id: &str) -> Result<(), HistoryError> {
    let mut statement = connection
        .prepare(
            "SELECT id FROM document_versions WHERE document_id=?1 ORDER BY sequence ASC LIMIT 2",
        )
        .map_err(|_| HistoryError::Io)?;
    let ids = statement
        .query_map([document_id], |row| row.get::<_, String>(0))
        .map_err(|_| HistoryError::Io)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| HistoryError::Io)?;
    let [oldest, second] = ids.as_slice() else {
        return Err(HistoryError::ChainCorrupt);
    };
    // Promote the next version to a checkpoint before dropping the oldest one.
    let content = load_content(connection, second)?;
    let hash = content_hash(&content);
    connection
        .execute(
            "UPDATE document_versions SET parent_id=NULL, base_content=?2, diff_json='[]', content_hash=?3 WHERE id=?1",
            params![second, content, hash],
        )
        .map_err(|_| HistoryError::Io)?;
    connection
        .execute("DELETE FROM document_versions WHERE id=?1", [oldest])
        .map_err(|_| HistoryError::Io)?;
    Ok(())
}

pub fn create_version(
    project_path: &Path,
    relative_path: &str,
    comment: &str,
) -> Result<VersionSummary, HistoryError> {
    create_version_with_options(project_path, relative_path, comment, false)
}

pub fn create_version_with_options(
    project_path: &Path,
    relative_path: &str,
    comment: &str,
    prune_oldest: bool,
) -> Result<VersionSummary, HistoryError> {
    if !is_history_document(relative_path) {
        return Err(HistoryError::InvalidDocument);
    }
    if comment.chars().count() > MAX_COMMENT_CHARS {
        return Err(HistoryError::InvalidDocument);
    }
    let document = document_for_path(project_path, relative_path)?;
    let data = documents::read_document(project_path, relative_path)
        .map_err(|_| HistoryError::InvalidDocument)?;
    let content = data.content;
    let mut connection = open(project_path)?;
    let transaction = connection.transaction().map_err(|_| HistoryError::Io)?;
    let latest = latest_version(&transaction, &document.id)?;
    // Snapshot fallback: when a diff is too large to compute, store the full
    // content as a checkpoint (base_content set) instead of failing the version.
    let (parent_id, base_content, diff_json) = match latest {
        None => (None, Some(content.clone()), "[]".to_string()),
        Some(latest) => {
            let latest_content = load_content(&transaction, &latest.id)?;
            if latest_content == content {
                return Err(HistoryError::EmptyDiff);
            }
            match diff::large_line_changes(&latest_content, &content) {
                Ok(changes) if !changes.is_empty() => (
                    Some(latest.id),
                    None,
                    serde_json::to_string(&changes).map_err(|_| HistoryError::ChainCorrupt)?,
                ),
                Ok(_) => return Err(HistoryError::EmptyDiff),
                Err(_) => (Some(latest.id), Some(content.clone()), "[]".to_string()),
            }
        }
    };
    if version_count(&transaction, &document.id)? >= MAX_VERSIONS_PER_DOCUMENT {
        if !prune_oldest {
            return Err(HistoryError::VersionLimit);
        }
        while version_count(&transaction, &document.id)? >= MAX_VERSIONS_PER_DOCUMENT {
            prune_oldest_version(&transaction, &document.id)?;
        }
    }
    let id = Uuid::new_v4().to_string();
    let created = now_ms();
    let hash = content_hash(&content);
    transaction
        .execute(
            "INSERT INTO document_versions(id, document_id, parent_id, base_content, diff_json, content_hash, comment, created_unix_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, document.id, parent_id, base_content, diff_json, hash, comment.trim(), created],
        )
        .map_err(|_| HistoryError::Io)?;
    let changes = if parent_id.is_some() {
        serde_json::from_str(&diff_json).map_err(|_| HistoryError::ChainCorrupt)?
    } else {
        Vec::new()
    };
    transaction.commit().map_err(|_| HistoryError::Io)?;
    let is_base = parent_id.is_none();
    Ok(VersionSummary {
        id,
        document_id: document.id,
        parent_id,
        comment: comment.trim().to_string(),
        created_unix_ms: created,
        content_hash: hash,
        is_base,
        changes,
    })
}

pub fn list_versions(
    project_path: &Path,
    relative_path: &str,
) -> Result<Vec<VersionSummary>, HistoryError> {
    if !is_history_document(relative_path) {
        return Err(HistoryError::InvalidDocument);
    }
    let document = document_for_path(project_path, relative_path)?;
    let connection = open(project_path)?;
    let mut statement = connection
        .prepare("SELECT id, document_id, parent_id, base_content, diff_json, content_hash, comment, created_unix_ms FROM document_versions WHERE document_id=?1 ORDER BY sequence DESC")
        .map_err(|_| HistoryError::Io)?;
    let rows = statement
        .query_map([document.id], version_row)
        .map_err(|_| HistoryError::Io)?;
    let mut versions = Vec::new();
    for row in rows {
        versions.push(version_summary(row.map_err(|_| HistoryError::Io)?)?);
    }
    Ok(versions)
}

pub fn restore_version(
    project_path: &Path,
    relative_path: &str,
    version_id: &str,
) -> Result<RestoreResult, HistoryError> {
    if !is_history_document(relative_path) {
        return Err(HistoryError::InvalidDocument);
    }
    let document = document_for_path(project_path, relative_path)?;
    let data = documents::read_document(project_path, relative_path)
        .map_err(|_| HistoryError::InvalidDocument)?;
    let current = data.content;
    let connection = open(project_path)?;
    let version = version_by_id(&connection, version_id)?;
    if version.document_id != document.id {
        return Err(HistoryError::InvalidVersion);
    }
    let target = load_content(&connection, version_id)?;
    if current == target {
        return Ok(RestoreResult {
            content: current,
            changed: false,
            safety_version_id: None,
        });
    }
    drop(connection);
    let safety_version_id =
        match create_version_with_options(project_path, relative_path, "Before restore", true) {
            Ok(version) => Some(version.id),
            Err(HistoryError::EmptyDiff) => None,
            Err(error) => return Err(error),
        };
    let written = documents::write_document(project_path, relative_path, Some(&current), &target)
        .map_err(|_| HistoryError::Conflict)?;
    Ok(RestoreResult {
        content: written.content,
        changed: true,
        safety_version_id,
    })
}

pub fn pending_documents(project_path: &Path) -> Result<Vec<PendingHistoryDocument>, HistoryError> {
    sync_documents(project_path)?;
    let connection = open(project_path)?;
    let mut statement = connection
        .prepare("SELECT id, relative_path FROM documents WHERE status='present' AND relative_path LIKE 'translations/%' ORDER BY relative_path")
        .map_err(|_| HistoryError::Io)?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|_| HistoryError::Io)?;
    let documents = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| HistoryError::Io)?;
    let mut pending = Vec::new();
    for (document_id, relative_path) in documents {
        if !is_text_document(&relative_path) {
            continue;
        }
        let Ok(data) = documents::read_document(project_path, &relative_path) else {
            continue;
        };
        if data.content.is_empty() {
            continue;
        }
        let latest = latest_version(&connection, &document_id)?;
        let (added, removed) = match latest {
            None => (data.content.lines().count(), 0),
            Some(latest) => {
                let latest_content = load_content(&connection, &latest.id)?;
                if latest_content == data.content {
                    continue;
                }
                match diff::large_line_changes(&latest_content, &data.content) {
                    Ok(changes) => (
                        changes
                            .iter()
                            .map(|change| change.new_text.lines().count())
                            .sum(),
                        changes
                            .iter()
                            .map(|change| change.old_text.lines().count())
                            .sum(),
                    ),
                    Err(_) => (data.content.lines().count(), latest_content.lines().count()),
                }
            }
        };
        let at_limit = version_count(&connection, &document_id)? >= MAX_VERSIONS_PER_DOCUMENT;
        pending.push(PendingHistoryDocument {
            relative_path,
            document_id,
            added,
            removed,
            at_limit,
        });
    }
    Ok(pending)
}

pub fn create_versions(
    project_path: &Path,
    relative_paths: &[String],
    comment: &str,
    prune_oldest: bool,
) -> Result<usize, HistoryError> {
    let mut created = 0;
    for relative_path in relative_paths {
        match create_version_with_options(project_path, relative_path, comment, prune_oldest) {
            Ok(_) => created += 1,
            Err(HistoryError::EmptyDiff) => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(created)
}

pub fn all_document_links(project_path: &Path) -> Result<Vec<DocumentLink>, HistoryError> {
    sync_documents(project_path)?;
    let connection = open(project_path)?;
    let mut statement = connection
        .prepare(
            "SELECT l.id, l.source_document_id, l.target_document_id, s.relative_path, t.relative_path, l.created_unix_ms \
FROM document_links l JOIN documents s ON s.id=l.source_document_id JOIN documents t ON t.id=l.target_document_id \
ORDER BY l.created_unix_ms",
        )
        .map_err(|_| HistoryError::Io)?;
    let rows = statement
        .query_map([], |row| {
            Ok(DocumentLink {
                id: row.get(0)?,
                source_document_id: row.get(1)?,
                target_document_id: row.get(2)?,
                source_path: row.get(3)?,
                target_path: row.get(4)?,
                created_unix_ms: row.get(5)?,
            })
        })
        .map_err(|_| HistoryError::Io)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|_| HistoryError::Io)
}

pub fn document_links(
    project_path: &Path,
    relative_path: &str,
) -> Result<Vec<DocumentLink>, HistoryError> {
    sync_documents(project_path)?;
    let connection = open(project_path)?;
    let mut statement = connection
        .prepare(
            "SELECT l.id, l.source_document_id, l.target_document_id, s.relative_path, t.relative_path, l.created_unix_ms \
FROM document_links l JOIN documents s ON s.id=l.source_document_id JOIN documents t ON t.id=l.target_document_id \
WHERE s.relative_path=?1 OR t.relative_path=?1 ORDER BY l.created_unix_ms",
        )
        .map_err(|_| HistoryError::Io)?;
    let rows = statement
        .query_map([relative_path], |row| {
            Ok(DocumentLink {
                id: row.get(0)?,
                source_document_id: row.get(1)?,
                target_document_id: row.get(2)?,
                source_path: row.get(3)?,
                target_path: row.get(4)?,
                created_unix_ms: row.get(5)?,
            })
        })
        .map_err(|_| HistoryError::Io)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|_| HistoryError::Io)
}

pub fn create_document_link(
    project_path: &Path,
    source_path: &str,
    target_path: &str,
) -> Result<DocumentLink, HistoryError> {
    if source_path == target_path {
        return Err(HistoryError::LinkSelf);
    }
    if !is_text_document(source_path) || !is_text_document(target_path) {
        return Err(HistoryError::TextRequired);
    }
    let documents = sync_documents(project_path)?;
    let source = documents
        .iter()
        .find(|document| document.relative_path == source_path)
        .cloned()
        .ok_or(HistoryError::InvalidDocument)?;
    let target = documents
        .iter()
        .find(|document| document.relative_path == target_path)
        .cloned()
        .ok_or(HistoryError::InvalidDocument)?;
    let id = Uuid::new_v4().to_string();
    let created = now_ms();
    let connection = open(project_path)?;
    let result = connection.execute(
        "INSERT INTO document_links(id, source_document_id, target_document_id, created_unix_ms) VALUES (?1, ?2, ?3, ?4)",
        params![id, source.id, target.id, created],
    );
    match result {
        Ok(_) => {}
        Err(rusqlite::Error::SqliteFailure(error, _))
            if error.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            return Err(HistoryError::LinkExists);
        }
        Err(_) => return Err(HistoryError::Io),
    }
    rebuild_block_links(project_path, &id)?;
    Ok(DocumentLink {
        id,
        source_document_id: source.id,
        target_document_id: target.id,
        source_path: source_path.to_string(),
        target_path: target_path.to_string(),
        created_unix_ms: created,
    })
}

pub fn delete_document_link(project_path: &Path, link_id: &str) -> Result<(), HistoryError> {
    let connection = open(project_path)?;
    let changed = connection
        .execute("DELETE FROM document_links WHERE id=?1", [link_id])
        .map_err(|_| HistoryError::Io)?;
    if changed == 0 {
        return Err(HistoryError::LinkMissing);
    }
    Ok(())
}

pub fn block_links(project_path: &Path, link_id: &str) -> Result<Vec<BlockLink>, HistoryError> {
    let connection = open(project_path)?;
    let mut statement = connection
        .prepare("SELECT id, link_id, source_start, source_end, target_start, target_end, confidence, origin FROM block_links WHERE link_id=?1 ORDER BY source_start")
        .map_err(|_| HistoryError::Io)?;
    let rows = statement
        .query_map([link_id], |row| {
            Ok(BlockLink {
                id: row.get(0)?,
                link_id: row.get(1)?,
                source_start: row.get::<_, i64>(2)? as usize,
                source_end: row.get::<_, i64>(3)? as usize,
                target_start: row.get::<_, i64>(4)? as usize,
                target_end: row.get::<_, i64>(5)? as usize,
                confidence: row.get(6)?,
                origin: row.get(7)?,
            })
        })
        .map_err(|_| HistoryError::Io)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|_| HistoryError::Io)
}

struct Paragraph {
    start: usize,
    end: usize,
}

fn paragraphs(text: &str) -> Vec<Paragraph> {
    let mut result = Vec::new();
    let mut current_start = None;
    let mut current_end = 0;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let line_utf16 = line.encode_utf16().count();
        if line.trim().is_empty() {
            if let Some(start) = current_start.take() {
                result.push(Paragraph {
                    start,
                    end: current_end,
                });
            }
        } else {
            if current_start.is_none() {
                current_start = Some(offset);
            }
            current_end = offset + line_utf16;
        }
        offset += line_utf16;
    }
    if let Some(start) = current_start {
        result.push(Paragraph {
            start,
            end: current_end,
        });
    }
    result
}

pub fn rebuild_block_links(
    project_path: &Path,
    link_id: &str,
) -> Result<Vec<BlockLink>, HistoryError> {
    let connection = open(project_path)?;
    let (source_path, target_path): (String, String) = connection
        .query_row(
            "SELECT s.relative_path, t.relative_path FROM document_links l JOIN documents s ON s.id=l.source_document_id JOIN documents t ON t.id=l.target_document_id WHERE l.id=?1",
            [link_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| HistoryError::Io)?
        .ok_or(HistoryError::LinkMissing)?;
    let source = documents::read_document(project_path, &source_path)
        .map_err(|_| HistoryError::TextRequired)?;
    let target = documents::read_document(project_path, &target_path)
        .map_err(|_| HistoryError::TextRequired)?;
    let source_paragraphs = paragraphs(&source.content);
    let target_paragraphs = paragraphs(&target.content);
    let exact = source_paragraphs.len() == target_paragraphs.len();
    let transaction = connection
        .unchecked_transaction()
        .map_err(|_| HistoryError::Io)?;
    transaction
        .execute("DELETE FROM block_links WHERE link_id=?1", [link_id])
        .map_err(|_| HistoryError::Io)?;
    let now = now_ms();
    for (source_paragraph, target_paragraph) in
        source_paragraphs.iter().zip(target_paragraphs.iter())
    {
        transaction
            .execute(
                "INSERT INTO block_links(link_id, source_start, source_end, target_start, target_end, confidence, origin, created_unix_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    link_id,
                    source_paragraph.start as i64,
                    source_paragraph.end as i64,
                    target_paragraph.start as i64,
                    target_paragraph.end as i64,
                    if exact { 1.0 } else { 0.5 },
                    if exact { "exact" } else { "uncertain" },
                    now
                ],
            )
            .map_err(|_| HistoryError::Io)?;
    }
    transaction.commit().map_err(|_| HistoryError::Io)?;
    block_links(project_path, link_id)
}

pub fn update_block_link(
    project_path: &Path,
    block_id: i64,
    target_start: usize,
    target_end: usize,
) -> Result<BlockLink, HistoryError> {
    if target_start >= target_end {
        return Err(HistoryError::InvalidVersion);
    }
    let connection = open(project_path)?;
    let link_id: String = connection
        .query_row(
            "SELECT link_id FROM block_links WHERE id=?1",
            [block_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| HistoryError::Io)?
        .ok_or(HistoryError::LinkMissing)?;
    let target_path: String = connection
        .query_row(
            "SELECT t.relative_path FROM document_links l JOIN documents t ON t.id=l.target_document_id WHERE l.id=?1",
            [&link_id],
            |row| row.get(0),
        )
        .map_err(|_| HistoryError::Io)?;
    let target = documents::read_document(project_path, &target_path)
        .map_err(|_| HistoryError::TextRequired)?;
    let length = target.content.encode_utf16().count();
    if target_end > length || target_start > length {
        return Err(HistoryError::InvalidVersion);
    }
    connection
        .execute(
            "UPDATE block_links SET target_start=?2, target_end=?3, confidence=1.0, origin='manual' WHERE id=?1",
            params![block_id, target_start as i64, target_end as i64],
        )
        .map_err(|_| HistoryError::Io)?;
    connection
        .query_row(
            "SELECT id, link_id, source_start, source_end, target_start, target_end, confidence, origin FROM block_links WHERE id=?1",
            [block_id],
            |row| {
                Ok(BlockLink {
                    id: row.get(0)?,
                    link_id: row.get(1)?,
                    source_start: row.get::<_, i64>(2)? as usize,
                    source_end: row.get::<_, i64>(3)? as usize,
                    target_start: row.get::<_, i64>(4)? as usize,
                    target_end: row.get::<_, i64>(5)? as usize,
                    confidence: row.get(6)?,
                    origin: row.get(7)?,
                })
            },
        )
        .map_err(|_| HistoryError::Io)
}

pub fn link_target_at(
    project_path: &Path,
    relative_path: &str,
    position: usize,
) -> Result<Option<LinkTarget>, HistoryError> {
    let connection = open(project_path)?;
    let mut matches = Vec::new();
    let row_to_target = |row: &rusqlite::Row<'_>| {
        Ok(LinkTarget {
            target_path: row.get(0)?,
            target_start: row.get::<_, i64>(1)? as usize,
            target_end: row.get::<_, i64>(2)? as usize,
            confidence: row.get(3)?,
            origin: row.get(4)?,
        })
    };
    let forward = "SELECT t.relative_path, b.target_start, b.target_end, b.confidence, b.origin \
FROM document_links l JOIN documents s ON s.id=l.source_document_id JOIN documents t ON t.id=l.target_document_id \
JOIN block_links b ON b.link_id=l.id \
WHERE s.relative_path=?1 AND b.source_start<=?2 AND b.source_end>?2";
    let reverse = "SELECT s.relative_path, b.source_start, b.source_end, b.confidence, b.origin \
FROM document_links l JOIN documents s ON s.id=l.source_document_id JOIN documents t ON t.id=l.target_document_id \
JOIN block_links b ON b.link_id=l.id \
WHERE t.relative_path=?1 AND b.target_start<=?2 AND b.target_end>?2";
    for query in [forward, reverse] {
        let mut statement = connection.prepare(query).map_err(|_| HistoryError::Io)?;
        let rows = statement
            .query_map(params![relative_path, position as i64], row_to_target)
            .map_err(|_| HistoryError::Io)?;
        for row in rows {
            matches.push(row.map_err(|_| HistoryError::Io)?);
        }
    }
    // Multiple different targets at one position means the mapping is ambiguous;
    // showing a guess is worse than showing nothing.
    let distinct = matches
        .iter()
        .map(|target| target.target_path.as_str())
        .collect::<HashSet<_>>();
    if distinct.len() == 1 {
        Ok(matches.into_iter().next())
    } else {
        Ok(None)
    }
}

pub fn verify_history(project_path: &Path, relative_path: &str) -> Result<bool, HistoryError> {
    if !is_history_document(relative_path) {
        return Err(HistoryError::InvalidDocument);
    }
    let document = document_for_path(project_path, relative_path)?;
    let connection = open(project_path)?;
    let mut statement = connection
        .prepare("SELECT id, document_id, parent_id, base_content, diff_json, content_hash, comment, created_unix_ms FROM document_versions WHERE document_id=?1 ORDER BY sequence")
        .map_err(|_| HistoryError::Io)?;
    let rows = statement
        .query_map([document.id], version_row)
        .map_err(|_| HistoryError::Io)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| HistoryError::Io)?;
    let mut content: Option<String> = None;
    for row in rows {
        if let Some(base) = row.base_content {
            content = Some(base);
        } else {
            let Some(current) = content else {
                return Ok(false);
            };
            let changes: Vec<TextChange> =
                serde_json::from_str(&row.diff_json).map_err(|_| HistoryError::ChainCorrupt)?;
            content = diff::apply_all(&current, &changes);
        }
        let Some(current) = content.as_ref() else {
            return Ok(false);
        };
        if content_hash(current) != row.content_hash {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{
        block_links, create_document_link, create_version, create_version_with_options,
        delete_document_link, document_for_path, document_links, link_target_at, list_versions,
        pending_documents, restore_version, sync_documents, update_block_link, verify_history,
        HistoryError, MAX_VERSIONS_PER_DOCUMENT,
    };
    use crate::documents::write_document;
    use crate::project::{FileSystemProjectRepository, ProjectRepository};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempProject {
        temp: PathBuf,
        project: PathBuf,
    }

    impl TempProject {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let temp = std::env::temp_dir().join(format!(
                "tworkspace-history-test-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&temp).unwrap();
            let project = FileSystemProjectRepository
                .create(&temp, "Book")
                .unwrap()
                .path;
            Self { temp, project }
        }

        fn write(&self, path: &str, content: &str) {
            write_document(&self.project, path, None, content).unwrap();
        }

        fn overwrite(&self, path: &str, previous: &str, content: &str) {
            write_document(&self.project, path, Some(previous), content).unwrap();
        }
    }

    impl Drop for TempProject {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.temp);
        }
    }

    #[test]
    fn document_registry_keeps_stable_ids_and_marks_missing_files() {
        let project = TempProject::new();
        project.write("translations/chapter.md", "one\ntwo\n");
        let first = sync_documents(&project.project).unwrap();
        assert_eq!(first.len(), 1);
        let second = sync_documents(&project.project).unwrap();
        assert_eq!(second[0].id, first[0].id);
        assert_eq!(second[0].relative_path, "translations/chapter.md");
        fs::remove_file(project.project.join("translations/chapter.md")).unwrap();
        let third = sync_documents(&project.project).unwrap();
        assert_eq!(third[0].id, first[0].id);
        assert_eq!(third[0].status, "missing");
        assert_eq!(
            document_for_path(&project.project, "translations/chapter.md")
                .unwrap()
                .status,
            "missing"
        );
    }

    #[test]
    fn versions_form_a_verified_diff_chain_and_restore_preserves_current() {
        let project = TempProject::new();
        project.write("translations/chapter.md", "one\ntwo\n");
        let base = create_version(&project.project, "translations/chapter.md", "base").unwrap();
        assert!(base.is_base);
        assert!(base.changes.is_empty());
        assert!(matches!(
            create_version(&project.project, "translations/chapter.md", "empty").unwrap_err(),
            HistoryError::EmptyDiff
        ));
        project.overwrite("translations/chapter.md", "one\ntwo\n", "one\nthree\n");
        let change = create_version(&project.project, "translations/chapter.md", "change").unwrap();
        assert_eq!(change.parent_id.as_deref(), Some(base.id.as_str()));
        assert_eq!(change.changes.len(), 1);
        assert!(verify_history(&project.project, "translations/chapter.md").unwrap());
        project.overwrite("translations/chapter.md", "one\nthree\n", "one\nfour\n");

        let restored =
            restore_version(&project.project, "translations/chapter.md", &base.id).unwrap();
        assert!(restored.changed);
        assert_eq!(restored.content, "one\ntwo\n");
        assert!(restored.safety_version_id.is_some());
        let versions = list_versions(&project.project, "translations/chapter.md").unwrap();
        assert_eq!(versions.len(), 3);
        assert_eq!(versions[0].comment, "Before restore");
        assert!(verify_history(&project.project, "translations/chapter.md").unwrap());
    }

    #[test]
    fn pending_documents_only_include_changed_translations() {
        let project = TempProject::new();
        project.write("translations/chapter.md", "one\n");
        project.write("originals/source.md", "source\n");
        create_version(&project.project, "translations/chapter.md", "base").unwrap();
        assert!(pending_documents(&project.project).unwrap().is_empty());
        project.overwrite("translations/chapter.md", "one\n", "one\ntwo\n");
        let pending = pending_documents(&project.project).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].relative_path, "translations/chapter.md");
        assert!(pending[0].added > 0);
    }

    #[test]
    fn document_links_map_paragraphs_and_can_be_corrected() {
        let project = TempProject::new();
        project.write("translations/source.md", "S1\n\nS2\n");
        project.write("translations/target.md", "T1\n\nT2\n");
        let link = create_document_link(
            &project.project,
            "translations/source.md",
            "translations/target.md",
        )
        .unwrap();
        assert_eq!(
            document_links(&project.project, "translations/source.md")
                .unwrap()
                .len(),
            1
        );
        let blocks = block_links(&project.project, &link.id).unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].confidence, 1.0);
        let target = link_target_at(&project.project, "translations/source.md", 0)
            .unwrap()
            .unwrap();
        assert_eq!(target.target_path, "translations/target.md");
        assert_eq!(target.target_start, blocks[0].target_start);
        let corrected = update_block_link(
            &project.project,
            blocks[1].id,
            blocks[1].target_start,
            blocks[1].target_end,
        )
        .unwrap();
        assert_eq!(corrected.origin, "manual");
        assert_eq!(corrected.confidence, 1.0);
        delete_document_link(&project.project, &link.id).unwrap();
        assert!(document_links(&project.project, "translations/source.md")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn migrates_v1_documents_table_and_keeps_ids() {
        let project = TempProject::new();
        project.write("translations/a.md", "x\n");
        let database = project.project.join(".workspace/history.sqlite");
        let connection = rusqlite::Connection::open(&database).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE documents (id TEXT PRIMARY KEY, relative_path TEXT NOT NULL UNIQUE, content_hash TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'present', created_unix_ms INTEGER NOT NULL, updated_unix_ms INTEGER NOT NULL);\
INSERT INTO documents(id, relative_path, status, created_unix_ms, updated_unix_ms) VALUES ('old-id', 'translations/a.md', 'present', 1, 1);\
PRAGMA user_version = 1;",
            )
            .unwrap();
        drop(connection);
        let documents = sync_documents(&project.project).unwrap();
        assert_eq!(documents[0].id, "old-id");
        let connection = rusqlite::Connection::open(&database).unwrap();
        let has_hash: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('documents') WHERE name='content_hash'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(has_hash, 0);
    }

    #[test]
    fn version_limit_requires_pruning_and_keeps_the_chain_valid() {
        let project = TempProject::new();
        project.write("translations/limited.md", "v0\n");
        create_version(&project.project, "translations/limited.md", "base").unwrap();
        let mut previous = "v0\n".to_string();
        for index in 1..MAX_VERSIONS_PER_DOCUMENT {
            let next = format!("v{index}\n");
            project.overwrite("translations/limited.md", &previous, &next);
            create_version(&project.project, "translations/limited.md", "change").unwrap();
            previous = next;
        }
        let next = "last\n";
        project.overwrite("translations/limited.md", &previous, next);
        assert!(matches!(
            create_version(&project.project, "translations/limited.md", "limit"),
            Err(HistoryError::VersionLimit)
        ));
        create_version_with_options(&project.project, "translations/limited.md", "prune", true)
            .unwrap();
        assert_eq!(
            list_versions(&project.project, "translations/limited.md")
                .unwrap()
                .len() as i64,
            MAX_VERSIONS_PER_DOCUMENT
        );
        assert!(verify_history(&project.project, "translations/limited.md").unwrap());
    }

    #[test]
    fn large_versions_use_a_diff_not_a_full_snapshot() {
        let project = TempProject::new();
        let big = "x".repeat(1_100_000) + "\n";
        project.write("translations/big.md", &big);
        let base = create_version(&project.project, "translations/big.md", "base").unwrap();
        assert!(base.is_base);
        let big_next = big.clone() + "extra\n";
        project.overwrite("translations/big.md", &big, &big_next);
        let version =
            create_version(&project.project, "translations/big.md", "large diff").unwrap();
        assert!(!version.is_base);
        assert!(!version.changes.is_empty());
        assert!(verify_history(&project.project, "translations/big.md").unwrap());
        assert_eq!(
            list_versions(&project.project, "translations/big.md")
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn ambiguous_link_target_is_not_guessed() {
        let project = TempProject::new();
        project.write("translations/source.md", "P1\n\nP2\n");
        project.write("translations/target1.md", "T1\n\nT2\n");
        project.write("translations/target2.md", "U1\n\nU2\n");
        create_document_link(
            &project.project,
            "translations/source.md",
            "translations/target1.md",
        )
        .unwrap();
        create_document_link(
            &project.project,
            "translations/source.md",
            "translations/target2.md",
        )
        .unwrap();
        assert!(
            link_target_at(&project.project, "translations/source.md", 0)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn links_reject_self_and_unsupported_text() {
        let project = TempProject::new();
        project.write("translations/source.md", "S1\n");
        assert!(matches!(
            create_document_link(
                &project.project,
                "translations/source.md",
                "translations/source.md"
            )
            .unwrap_err(),
            HistoryError::LinkSelf
        ));
        fs::write(
            project.project.join("originals/book.pdf"),
            b"not a real pdf",
        )
        .unwrap();
        assert!(matches!(
            create_document_link(
                &project.project,
                "translations/source.md",
                "originals/book.pdf"
            )
            .unwrap_err(),
            HistoryError::TextRequired
        ));
    }
}
