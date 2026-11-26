use crate::project::{FileSystemProjectRepository, ProjectRepository};
use rusqlite::{params, Connection, OptionalExtension};
use rust_stemmers::{Algorithm, Stemmer};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

const DB_RELATIVE_PATH: &str = "dictionary/dictionary.sqlite";
const SCHEMA_VERSION: i64 = 1;
const MAX_IMPORT_BYTES: usize = 20 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DictionaryEntry {
    pub id: Option<i64>,
    pub expression: String,
    pub translation: String,
    #[serde(default)]
    pub additional_values: Vec<String>,
    pub source_language: String,
    pub target_language: String,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub source_document: String,
    #[serde(default)]
    pub source_chapter: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub created_unix_ms: i64,
    #[serde(default)]
    pub modified_unix_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DictionaryImportIssue {
    pub row: usize,
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub existing_entry_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DictionaryImportReport {
    pub imported: usize,
    pub duplicates: usize,
    pub issues: Vec<DictionaryImportIssue>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GlobalDictionaryEntry {
    pub project_path: PathBuf,
    pub project_name: String,
    pub entry: DictionaryEntry,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DictionaryTextRange {
    pub start: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DictionaryTextMatch {
    pub start: usize,
    pub end: usize,
    pub translation: String,
}

pub trait MorphologyProvider {
    fn stem(&self, token: &str, language: &str) -> Option<String>;
}

pub struct SnowballMorphologyProvider {
    english: Stemmer,
    russian: Stemmer,
}

impl Default for SnowballMorphologyProvider {
    fn default() -> Self {
        Self {
            english: Stemmer::create(Algorithm::English),
            russian: Stemmer::create(Algorithm::Russian),
        }
    }
}

impl MorphologyProvider for SnowballMorphologyProvider {
    fn stem(&self, token: &str, language: &str) -> Option<String> {
        let stemmer = match language.trim().to_ascii_lowercase().as_str() {
            "en" | "eng" | "english" => &self.english,
            "ru" | "rus" | "russian" => &self.russian,
            _ => return None,
        };
        let token = token.to_lowercase();
        Some(stemmer.stem(&token).into_owned())
    }
}

#[derive(Debug)]
pub enum DictionaryError {
    InvalidProject,
    InvalidEntry(&'static str),
    Duplicate(i64),
    Io,
    Sql(rusqlite::Error),
    Json(serde_json::Error),
    Csv(csv::Error),
}

impl fmt::Display for DictionaryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProject => f.write_str("not_project"),
            Self::InvalidEntry(code) => write!(f, "invalid_entry:{code}"),
            Self::Duplicate(id) => write!(f, "duplicate:{id}"),
            Self::Io => f.write_str("dictionary_io_error"),
            Self::Sql(error) => write!(f, "dictionary_database_error:{error}"),
            Self::Json(error) => write!(f, "dictionary_json_error:{error}"),
            Self::Csv(error) => write!(f, "dictionary_csv_error:{error}"),
        }
    }
}

impl std::error::Error for DictionaryError {}
impl From<rusqlite::Error> for DictionaryError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sql(e)
    }
}
impl From<serde_json::Error> for DictionaryError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}
impl From<csv::Error> for DictionaryError {
    fn from(e: csv::Error) -> Self {
        Self::Csv(e)
    }
}

fn database_path(project_path: &Path) -> Result<PathBuf, DictionaryError> {
    let project = FileSystemProjectRepository
        .open(project_path)
        .map_err(|_| DictionaryError::InvalidProject)?;
    let database = project.path.join(DB_RELATIVE_PATH);
    let parent = database.parent().ok_or(DictionaryError::InvalidProject)?;
    if !parent.is_dir()
        || !parent
            .canonicalize()
            .map_err(|_| DictionaryError::InvalidProject)?
            .starts_with(&project.path)
    {
        return Err(DictionaryError::InvalidProject);
    }
    if fs::symlink_metadata(&database).is_ok_and(|m| !m.file_type().is_file()) {
        return Err(DictionaryError::InvalidProject);
    }
    Ok(database)
}

fn open(project_path: &Path) -> Result<Connection, DictionaryError> {
    let path = database_path(project_path)?;
    let mut connection = Connection::open(path)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    migrate(&mut connection)?;
    Ok(connection)
}

fn migrate(connection: &mut Connection) -> Result<(), DictionaryError> {
    let transaction =
        connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version: i64 = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(DictionaryError::InvalidEntry("unsupported_schema"));
    }
    if version == 0 {
        transaction.execute_batch(r#"
            CREATE TABLE dictionary_entries (
                id INTEGER PRIMARY KEY,
                expression TEXT NOT NULL CHECK(length(trim(expression)) > 0),
                normalized_expression TEXT NOT NULL,
                translation TEXT NOT NULL CHECK(length(trim(translation)) > 0),
                additional_values_json TEXT NOT NULL DEFAULT '[]',
                source_language TEXT NOT NULL CHECK(length(trim(source_language)) > 0),
                target_language TEXT NOT NULL CHECK(length(trim(target_language)) > 0),
                context TEXT NOT NULL DEFAULT '', source_document TEXT NOT NULL DEFAULT '',
                source_chapter TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                created_unix_ms INTEGER NOT NULL, modified_unix_ms INTEGER NOT NULL
            );
            CREATE UNIQUE INDEX dictionary_entry_key ON dictionary_entries(normalized_expression, lower(source_language), lower(target_language));
            CREATE INDEX dictionary_entry_languages ON dictionary_entries(source_language, target_language);
            CREATE TABLE dictionary_preferences (key TEXT PRIMARY KEY, value_json TEXT NOT NULL);
            INSERT INTO dictionary_preferences (key, value_json) VALUES ('highlight_tags', '["name"]');
            PRAGMA user_version = 1;"#)?;
    }
    transaction.commit()?;
    Ok(())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}
fn normalized(expression: &str) -> String {
    expression
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn normalized_language(language: &str) -> String {
    language.trim().to_lowercase()
}
fn validate(entry: &DictionaryEntry) -> Result<(), DictionaryError> {
    if entry.expression.trim().is_empty() {
        return Err(DictionaryError::InvalidEntry("expression_required"));
    }
    if entry.expression.chars().count() > 512 {
        return Err(DictionaryError::InvalidEntry("expression_too_long"));
    }
    if entry.translation.trim().is_empty() {
        return Err(DictionaryError::InvalidEntry("translation_required"));
    }
    if entry.translation.chars().count() > 10_000
        || entry.context.chars().count() > 20_000
        || entry.note.chars().count() > 20_000
        || entry.source_document.chars().count() > 1024
        || entry.source_chapter.chars().count() > 1024
        || entry.additional_values.len() > 100
        || entry.tags.len() > 100
        || entry.tags.iter().any(|tag| tag.chars().count() > 80)
    {
        return Err(DictionaryError::InvalidEntry("field_limit_exceeded"));
    }
    if entry.source_language.trim().is_empty() || entry.target_language.trim().is_empty() {
        return Err(DictionaryError::InvalidEntry("language_required"));
    }
    Ok(())
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<DictionaryEntry> {
    let additional: String = row.get(4)?;
    let tags: String = row.get(12)?;
    Ok(DictionaryEntry {
        id: Some(row.get(0)?),
        expression: row.get(1)?,
        translation: row.get(3)?,
        additional_values: serde_json::from_str(&additional).unwrap_or_default(),
        source_language: row.get(5)?,
        target_language: row.get(6)?,
        context: row.get(7)?,
        source_document: row.get(8)?,
        source_chapter: row.get(9)?,
        note: row.get(10)?,
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        created_unix_ms: row.get(11)?,
        modified_unix_ms: row.get(13)?,
    })
}

const SELECT_FIELDS: &str = "id, expression, normalized_expression, translation, additional_values_json, source_language, target_language, context, source_document, source_chapter, note, created_unix_ms, tags_json, modified_unix_ms";

fn insert(connection: &Connection, entry: &DictionaryEntry) -> Result<i64, DictionaryError> {
    validate(entry)?;
    let key = normalized(&entry.expression);
    let source_language = normalized_language(&entry.source_language);
    let target_language = normalized_language(&entry.target_language);
    let existing: Option<i64> = connection.query_row("SELECT id FROM dictionary_entries WHERE normalized_expression = ?1 AND source_language=?2 AND target_language=?3", params![key, source_language, target_language], |row| row.get(0)).optional()?;
    if let Some(id) = existing {
        return Err(DictionaryError::Duplicate(id));
    }
    let now = now_ms();
    connection.execute("INSERT INTO dictionary_entries (expression, normalized_expression, translation, additional_values_json, source_language, target_language, context, source_document, source_chapter, note, tags_json, created_unix_ms, modified_unix_ms) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)", params![entry.expression.trim(), key, entry.translation.trim(), serde_json::to_string(&entry.additional_values)?, source_language, target_language, entry.context, entry.source_document, entry.source_chapter, entry.note, serde_json::to_string(&entry.tags)?, now])?;
    Ok(connection.last_insert_rowid())
}

pub fn list(
    project: &Path,
    query: &str,
    source_language: Option<&str>,
    target_language: Option<&str>,
    tag: Option<&str>,
) -> Result<Vec<DictionaryEntry>, DictionaryError> {
    if query.chars().count() > 500
        || source_language.is_some_and(|language| language.chars().count() > 80)
        || target_language.is_some_and(|language| language.chars().count() > 80)
        || tag.is_some_and(|value| value.chars().count() > 80)
    {
        return Err(DictionaryError::InvalidEntry("search_limit_exceeded"));
    }
    let connection = open(project)?;
    let escaped_query = query
        .trim()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let mut statement = connection.prepare(&format!("SELECT {SELECT_FIELDS} FROM dictionary_entries WHERE (?1='' OR expression LIKE '%' || ?1 || '%' ESCAPE '\\' OR translation LIKE '%' || ?1 || '%' ESCAPE '\\' OR note LIKE '%' || ?1 || '%' ESCAPE '\\') AND (?2 IS NULL OR source_language=?2) AND (?3 IS NULL OR target_language=?3) AND (?4 IS NULL OR EXISTS (SELECT 1 FROM json_each(tags_json) WHERE value=?4)) ORDER BY expression COLLATE NOCASE, id"))?;
    let rows = statement.query_map(
        params![escaped_query, source_language, target_language, tag],
        row_to_entry,
    )?;
    let entries = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(entries)
}

pub fn search_projects(
    project_paths: &[PathBuf],
    query: &str,
    source_language: Option<&str>,
    target_language: Option<&str>,
    tag: Option<&str>,
) -> Vec<GlobalDictionaryEntry> {
    let mut results = Vec::new();
    for path in project_paths {
        let Ok(project) = FileSystemProjectRepository.open(path) else {
            continue;
        };
        let Ok(entries) = list(&project.path, query, source_language, target_language, tag) else {
            continue;
        };
        results.extend(entries.into_iter().map(|entry| GlobalDictionaryEntry {
            project_path: project.path.clone(),
            project_name: project.manifest.name.clone(),
            entry,
        }));
    }
    results
}

fn word_tokens(text: &str) -> Vec<(usize, usize, String)> {
    let mut tokens = Vec::new();
    let mut start = None;
    let mut utf16_offset = 0;
    for character in text.chars() {
        let is_word = character.is_alphanumeric()
            || matches!(character as u32, 0x0300..=0x036f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff | 0xfe20..=0xfe2f);
        if is_word && start.is_none() {
            start = Some((utf16_offset, String::new()));
        }
        if let Some((_, token)) = start.as_mut() {
            if is_word {
                token.push(character);
            }
        }
        if !is_word {
            if let Some((token_start, token)) = start.take() {
                tokens.push((token_start, utf16_offset, token));
            }
        }
        utf16_offset += character.len_utf16();
    }
    if let Some((token_start, token)) = start {
        tokens.push((token_start, utf16_offset, token));
    }
    tokens
}

pub fn find_text_matches(
    project: &Path,
    ranges: &[DictionaryTextRange],
) -> Result<Vec<DictionaryTextMatch>, DictionaryError> {
    if ranges.len() > 64 || ranges.iter().map(|range| range.text.len()).sum::<usize>() > 128 * 1024
    {
        return Err(DictionaryError::InvalidEntry("text_range_limit_exceeded"));
    }
    let entries = list(project, "", None, None, None)?;
    let enabled_tags = get_highlight_tags(project)?;
    let provider = SnowballMorphologyProvider::default();
    let mut patterns: HashMap<(String, Vec<String>), String> = HashMap::new();
    let mut word_lengths: HashMap<String, std::collections::BTreeSet<usize>> = HashMap::new();
    for entry in entries
        .into_iter()
        .filter(|entry| entry.tags.iter().any(|tag| enabled_tags.contains(tag)))
    {
        let language = entry.source_language.trim().to_ascii_lowercase();
        if provider.stem("a", &language).is_none() {
            continue;
        }
        let tokens = word_tokens(&entry.expression);
        if tokens.is_empty() {
            continue;
        }
        let stems = tokens
            .iter()
            .filter_map(|(_, _, token)| provider.stem(token, &language))
            .collect::<Vec<_>>();
        if stems.len() != tokens.len() {
            continue;
        }
        word_lengths
            .entry(language.clone())
            .or_default()
            .insert(stems.len());
        patterns
            .entry((language, stems))
            .or_insert(entry.translation);
    }

    let mut matches = HashMap::<(usize, usize), String>::new();
    for range in ranges {
        let tokens = word_tokens(&range.text);
        let languages = word_lengths.keys().cloned().collect::<Vec<_>>();
        for language in languages {
            let lengths = &word_lengths[&language];
            let stemmed = tokens
                .iter()
                .map(|(_, _, token)| provider.stem(token, &language))
                .collect::<Vec<_>>();
            for start in 0..tokens.len() {
                for &length in lengths.range(..=tokens.len() - start) {
                    let Some(stems) = stemmed[start..start + length]
                        .iter()
                        .cloned()
                        .collect::<Option<Vec<_>>>()
                    else {
                        continue;
                    };
                    if let Some(translation) = patterns.get(&(language.clone(), stems)) {
                        let from = range.start + tokens[start].0;
                        let to = range.start + tokens[start + length - 1].1;
                        matches
                            .entry((from, to))
                            .or_insert_with(|| translation.clone());
                    }
                }
            }
        }
    }
    Ok(matches
        .into_iter()
        .map(|((start, end), translation)| DictionaryTextMatch {
            start,
            end,
            translation,
        })
        .collect())
}

pub fn add(project: &Path, entry: &DictionaryEntry) -> Result<DictionaryEntry, DictionaryError> {
    let connection = open(project)?;
    let id = insert(&connection, entry)?;
    get_with_connection(&connection, id)?.ok_or(DictionaryError::InvalidEntry("not_found"))
}

pub fn update(project: &Path, entry: &DictionaryEntry) -> Result<DictionaryEntry, DictionaryError> {
    let id = entry
        .id
        .ok_or(DictionaryError::InvalidEntry("id_required"))?;
    validate(entry)?;
    let connection = open(project)?;
    let key = normalized(&entry.expression);
    let source_language = normalized_language(&entry.source_language);
    let target_language = normalized_language(&entry.target_language);
    let conflict: Option<i64> = connection.query_row("SELECT id FROM dictionary_entries WHERE normalized_expression=?1 AND source_language=?2 AND target_language=?3 AND id<>?4", params![key, source_language, target_language, id], |r| r.get(0)).optional()?;
    if let Some(other) = conflict {
        return Err(DictionaryError::Duplicate(other));
    }
    let count = connection.execute("UPDATE dictionary_entries SET expression=?1, normalized_expression=?2, translation=?3, additional_values_json=?4, source_language=?5, target_language=?6, context=?7, source_document=?8, source_chapter=?9, note=?10, tags_json=?11, modified_unix_ms=?12 WHERE id=?13", params![entry.expression.trim(), key, entry.translation.trim(), serde_json::to_string(&entry.additional_values)?, source_language, target_language, entry.context, entry.source_document, entry.source_chapter, entry.note, serde_json::to_string(&entry.tags)?, now_ms(), id])?;
    if count == 0 {
        return Err(DictionaryError::InvalidEntry("not_found"));
    }
    get_with_connection(&connection, id)?.ok_or(DictionaryError::InvalidEntry("not_found"))
}

pub fn delete(project: &Path, id: i64) -> Result<(), DictionaryError> {
    open(project)?.execute("DELETE FROM dictionary_entries WHERE id=?1", [id])?;
    Ok(())
}

pub fn list_tags(project: &Path) -> Result<Vec<String>, DictionaryError> {
    let connection = open(project)?;
    let mut statement = connection.prepare("SELECT DISTINCT value FROM dictionary_entries, json_each(tags_json) WHERE value <> '' ORDER BY value COLLATE NOCASE")?;
    let tags = statement
        .query_map([], |row| row.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(tags)
}

pub fn get_highlight_tags(project: &Path) -> Result<Vec<String>, DictionaryError> {
    let connection = open(project)?;
    let value: Option<String> = connection
        .query_row(
            "SELECT value_json FROM dictionary_preferences WHERE key='highlight_tags'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value
        .map(|json| serde_json::from_str(&json).unwrap_or_else(|_| vec!["name".into()]))
        .unwrap_or_else(|| vec!["name".into()]))
}

pub fn set_highlight_tags(project: &Path, tags: &[String]) -> Result<Vec<String>, DictionaryError> {
    if tags.len() > 100 || tags.iter().any(|tag| tag.chars().count() > 80) {
        return Err(DictionaryError::InvalidEntry("tag_limit_exceeded"));
    }
    let tags = tags
        .iter()
        .map(|tag| tag.trim())
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let connection = open(project)?;
    connection.execute("INSERT INTO dictionary_preferences (key, value_json) VALUES ('highlight_tags', ?1) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json", [serde_json::to_string(&tags)?])?;
    Ok(tags)
}

fn get_with_connection(
    connection: &Connection,
    id: i64,
) -> Result<Option<DictionaryEntry>, DictionaryError> {
    Ok(connection
        .query_row(
            &format!("SELECT {SELECT_FIELDS} FROM dictionary_entries WHERE id=?1"),
            [id],
            row_to_entry,
        )
        .optional()?)
}

pub fn import_json(
    project: &Path,
    bytes: &[u8],
) -> Result<DictionaryImportReport, DictionaryError> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(DictionaryError::InvalidEntry("import_size_limit_exceeded"));
    }
    let values: Vec<serde_json::Value> = serde_json::from_slice(bytes)?;
    let mut entries = Vec::new();
    let mut issues = Vec::new();
    for (index, value) in values.into_iter().enumerate() {
        match serde_json::from_value(value) {
            Ok(entry) => entries.push((index + 1, entry)),
            Err(error) => issues.push(DictionaryImportIssue {
                row: index + 1,
                code: "invalid_json_row".into(),
                message: error.to_string(),
                existing_entry_id: None,
            }),
        }
    }
    let mut report = import_rows(project, entries)?;
    report.issues.extend(issues);
    report.issues.sort_by_key(|issue| issue.row);
    Ok(report)
}

pub fn import_csv(project: &Path, bytes: &[u8]) -> Result<DictionaryImportReport, DictionaryError> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(DictionaryError::InvalidEntry("import_size_limit_exceeded"));
    }
    #[derive(Deserialize)]
    struct CsvEntry {
        expression: String,
        translation: String,
        additional_values: String,
        source_language: String,
        target_language: String,
        context: String,
        source_document: String,
        source_chapter: String,
        note: String,
        tags: String,
    }
    let mut reader = csv::Reader::from_reader(bytes);
    let mut entries = Vec::new();
    let mut issues = Vec::new();
    for (index, result) in reader.deserialize::<CsvEntry>().enumerate() {
        match result {
            Ok(row) => match (
                serde_json::from_str(&row.additional_values),
                serde_json::from_str(&row.tags),
            ) {
                (Ok(additional_values), Ok(tags)) => entries.push((
                    index + 2,
                    DictionaryEntry {
                        id: None,
                        expression: row.expression,
                        translation: row.translation,
                        additional_values,
                        source_language: row.source_language,
                        target_language: row.target_language,
                        context: row.context,
                        source_document: row.source_document,
                        source_chapter: row.source_chapter,
                        note: row.note,
                        tags,
                        created_unix_ms: 0,
                        modified_unix_ms: 0,
                    },
                )),
                _ => issues.push(DictionaryImportIssue {
                    row: index + 2,
                    code: "invalid_csv_row".into(),
                    message: "additional_values and tags must be JSON arrays".into(),
                    existing_entry_id: None,
                }),
            },
            Err(error) => issues.push(DictionaryImportIssue {
                row: index + 2,
                code: "invalid_csv_row".into(),
                message: error.to_string(),
                existing_entry_id: None,
            }),
        }
    }
    let mut report = import_rows(project, entries)?;
    report.issues.splice(0..0, issues);
    report.issues.sort_by_key(|issue| issue.row);
    Ok(report)
}

fn import_rows(
    project: &Path,
    entries: Vec<(usize, DictionaryEntry)>,
) -> Result<DictionaryImportReport, DictionaryError> {
    let mut connection = open(project)?;
    let transaction = connection.transaction()?;
    let mut report = DictionaryImportReport {
        imported: 0,
        duplicates: 0,
        issues: Vec::new(),
    };
    for (row_number, entry) in entries {
        match insert(&transaction, &entry) {
            Ok(_) => report.imported += 1,
            Err(DictionaryError::Duplicate(existing_id)) => {
                report.duplicates += 1;
                report.issues.push(DictionaryImportIssue {
                    row: row_number,
                    code: "duplicate".into(),
                    message: "entry already exists".into(),
                    existing_entry_id: Some(existing_id),
                });
            }
            Err(error) => report.issues.push(DictionaryImportIssue {
                row: row_number,
                code: "invalid_entry".into(),
                message: error.to_string(),
                existing_entry_id: None,
            }),
        }
    }
    transaction.commit()?;
    Ok(report)
}

pub fn export_json(project: &Path) -> Result<Vec<u8>, DictionaryError> {
    Ok(serde_json::to_vec_pretty(&list(
        project, "", None, None, None,
    )?)?)
}
pub fn export_csv(project: &Path) -> Result<Vec<u8>, DictionaryError> {
    #[derive(Serialize)]
    struct CsvEntry<'a> {
        expression: &'a str,
        translation: &'a str,
        additional_values: String,
        source_language: &'a str,
        target_language: &'a str,
        context: &'a str,
        source_document: &'a str,
        source_chapter: &'a str,
        note: &'a str,
        tags: String,
    }
    let mut writer = csv::Writer::from_writer(Vec::new());
    for entry in list(project, "", None, None, None)? {
        writer.serialize(CsvEntry {
            expression: &entry.expression,
            translation: &entry.translation,
            additional_values: serde_json::to_string(&entry.additional_values)?,
            source_language: &entry.source_language,
            target_language: &entry.target_language,
            context: &entry.context,
            source_document: &entry.source_document,
            source_chapter: &entry.source_chapter,
            note: &entry.note,
            tags: serde_json::to_string(&entry.tags)?,
        })?;
    }
    writer.into_inner().map_err(|_| DictionaryError::Io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{FileSystemProjectRepository, ProjectRepository};

    fn project() -> (PathBuf, PathBuf) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let temp = std::env::temp_dir().join(format!(
            "tworkspace-dictionary-test-{}-{}-{}",
            std::process::id(),
            now_ms(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&temp).unwrap();
        let project = FileSystemProjectRepository.create(&temp, "Book").unwrap();
        (temp, project.path)
    }
    fn entry(expression: &str) -> DictionaryEntry {
        DictionaryEntry {
            id: None,
            expression: expression.into(),
            translation: "Перевод".into(),
            additional_values: vec!["доп.".into()],
            source_language: "en".into(),
            target_language: "ru".into(),
            context: "Context".into(),
            source_document: String::new(),
            source_chapter: String::new(),
            note: String::new(),
            tags: vec!["name".into()],
            created_unix_ms: 0,
            modified_unix_ms: 0,
        }
    }
    #[test]
    fn creates_schema_and_crud_records() {
        let (temp, path) = project();
        let created = add(&path, &entry("Blackwood")).unwrap();
        assert!(created.id.is_some());
        assert_eq!(
            list(&path, "black", None, None, None).unwrap(),
            vec![created.clone()]
        );
        assert_eq!(
            list(&path, "", Some("en"), Some("ru"), Some("name"))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(get_highlight_tags(&path).unwrap(), vec!["name"]);
        assert_eq!(list_tags(&path).unwrap(), vec!["name"]);
        assert_eq!(
            set_highlight_tags(&path, &["term".into()]).unwrap(),
            vec!["term"]
        );
        assert_eq!(get_highlight_tags(&path).unwrap(), vec!["term"]);
        let mut changed = created.clone();
        changed.note = "note".into();
        assert_eq!(update(&path, &changed).unwrap().note, "note");
        delete(&path, created.id.unwrap()).unwrap();
        assert!(list(&path, "", None, None, None).unwrap().is_empty());
        let _ = fs::remove_dir_all(temp);
    }
    #[test]
    fn normalized_duplicate_is_reported_not_merged() {
        let (temp, path) = project();
        add(&path, &entry("Blackwood")).unwrap();
        assert!(matches!(
            add(&path, &entry("  BLACKWOOD ")),
            Err(DictionaryError::Duplicate(_))
        ));
        let mut differently_cased = entry("Blackwood");
        differently_cased.source_language = "EN".into();
        assert!(matches!(
            add(&path, &differently_cased),
            Err(DictionaryError::Duplicate(_))
        ));
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn search_treats_sql_wildcards_as_literal_text() {
        let (temp, path) = project();
        add(&path, &entry("100% ready")).unwrap();
        add(&path, &entry("100X ready")).unwrap();
        let matches = list(&path, "100%", None, None, None).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].expression, "100% ready");
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn snowball_provider_supports_english_and_russian_and_falls_back_elsewhere() {
        let provider = SnowballMorphologyProvider::default();
        assert_eq!(provider.stem("running", "en").as_deref(), Some("run"));
        assert_eq!(provider.stem("машины", "ru"), provider.stem("машина", "ru"));
        assert_eq!(provider.stem("laufen", "de"), None);
    }

    #[test]
    fn morphology_matches_inflected_words_with_utf16_offsets() {
        let (temp, path) = project();
        let mut term = entry("машина");
        term.source_language = "ru".into();
        add(&path, &term).unwrap();
        let matches = find_text_matches(
            &path,
            &[DictionaryTextRange {
                start: 20,
                text: "Я вижу машины.".into(),
            }],
        )
        .unwrap();
        assert_eq!(
            matches,
            vec![DictionaryTextMatch {
                start: 27,
                end: 33,
                translation: "Перевод".into()
            }]
        );
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn global_search_skips_unavailable_projects_and_reports_valid_project_names() {
        let (temp, path) = project();
        add(&path, &entry("Blackwood")).unwrap();
        let results = search_projects(
            &[path.clone(), temp.join("missing")],
            "black",
            None,
            None,
            None,
        );
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].project_name, "Book");
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    fn json_import_reports_bad_rows_and_keeps_valid_entries() {
        let (temp, path) = project();
        let bytes = r#"[
            {"expression":"tree","translation":"дерево","source_language":"en","target_language":"ru"},
            {"expression":"broken"}
        ]"#
        .as_bytes();
        let report = import_json(&path, bytes).unwrap();
        assert_eq!(report.imported, 1);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.issues[0].row, 2);
        let _ = fs::remove_dir_all(temp);
    }
    #[test]
    fn csv_and_json_round_trip_with_duplicate_report() {
        let (temp, path) = project();
        add(&path, &entry("Blackwood")).unwrap();
        let csv = export_csv(&path).unwrap();
        let json = export_json(&path).unwrap();
        let (temp2, imported_path) = project();
        let report = import_csv(&imported_path, &csv).unwrap();
        assert_eq!(report.imported, 1);
        let duplicate_report = import_csv(&imported_path, &csv).unwrap();
        assert_eq!(duplicate_report.duplicates, 1);
        assert_eq!(duplicate_report.issues[0].row, 2);
        assert!(duplicate_report.issues[0].existing_entry_id.is_some());
        let report = import_json(&imported_path, &json).unwrap();
        assert_eq!(report.duplicates, 1);
        let _ = fs::remove_dir_all(temp);
        let _ = fs::remove_dir_all(temp2);
    }
}
