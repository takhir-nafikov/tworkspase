use crate::documents::{read_document, write_document, DocumentError};
use crate::project::{FileSystemProjectRepository, ProjectRepository};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DB_RELATIVE_PATH: &str = ".workspace/translation.sqlite";
const GOOGLE_ENDPOINT: &str = "https://translation.googleapis.com/language/translate/v2";
const DEEPL_PAID_ENDPOINT: &str = "https://api.deepl.com/v2/translate";
const DEEPL_FREE_ENDPOINT: &str = "https://api-free.deepl.com/v2/translate";
const CACHE_SCHEMA: i64 = 6;
const MAX_TEXT_BYTES: usize = 100 * 1024;

fn libretranslate_request_body(request: &TranslationRequest) -> serde_json::Value {
    let mut body = serde_json::json!({
        "q": request.text,
        "source": request.source_language,
        "target": request.target_language,
        "format": "text"
    });
    if !request.api_key.trim().is_empty() {
        body["api_key"] = request.api_key.trim().into();
    }
    body
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TranslationProviderId {
    Google,
    #[serde(rename = "deepl")]
    DeepL,
    #[serde(rename = "libretranslate")]
    LibreTranslate,
}

impl TranslationProviderId {
    fn as_str(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::DeepL => "deepl",
            Self::LibreTranslate => "libretranslate",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslationRequest {
    pub provider: TranslationProviderId,
    pub source_language: String,
    pub target_language: String,
    pub text: String,
    pub api_key: String,
    #[serde(default)]
    pub provider_url: String,
    #[serde(default)]
    pub provider_config_id: String,
    #[serde(default = "default_timeout_seconds")]
    pub timeout_seconds: u16,
    #[serde(default = "default_max_text_bytes")]
    pub max_text_bytes: u32,
    #[serde(default)]
    pub force: bool,
}

fn default_timeout_seconds() -> u16 {
    45
}
fn default_max_text_bytes() -> u32 {
    MAX_TEXT_BYTES as u32
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslationResult {
    pub translated_text: String,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslationLanguage {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslationJob {
    pub id: String,
    pub source_path: String,
    pub output_path: String,
    pub source_hash: String,
    pub source_language: String,
    pub target_language: String,
    pub provider: TranslationProviderId,
    pub provider_config_id: String,
    pub provider_url: String,
    pub timeout_seconds: u16,
    pub max_text_bytes: u32,
    pub status: String,
    pub total_blocks: usize,
    pub completed_blocks: usize,
    pub failed_blocks: usize,
    pub failed_block_ordinals: Vec<usize>,
    pub error_code: Option<String>,
    pub retry_after_unix_ms: Option<i64>,
    pub last_output_hash: Option<String>,
    pub created_unix_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslationBlock {
    pub ordinal: usize,
    pub text: String,
    pub translated_text: Option<String>,
    pub failed: bool,
}

pub struct NewTranslationJob<'a> {
    pub id: &'a str,
    pub source_path: &'a str,
    pub output_path: &'a str,
    pub source: &'a str,
    pub source_language: &'a str,
    pub target_language: &'a str,
    pub provider: TranslationProviderId,
    pub provider_config_id: &'a str,
    pub provider_url: &'a str,
    pub timeout_seconds: u16,
    pub max_text_bytes: u32,
    pub block_size: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct TranslationError {
    pub code: &'static str,
    pub retry_after_seconds: Option<u64>,
}

pub trait TranslationProvider: Send + Sync {
    fn id(&self) -> TranslationProviderId;
    fn translate<'a>(
        &'a self,
        request: &'a TranslationRequest,
    ) -> Pin<Box<dyn Future<Output = Result<String, TranslationError>> + Send + 'a>>;
}

pub struct GoogleTranslationProvider;
pub struct DeepLTranslationProvider;
pub struct LibreTranslateProvider;

impl TranslationProvider for GoogleTranslationProvider {
    fn id(&self) -> TranslationProviderId {
        TranslationProviderId::Google
    }
    fn translate<'a>(
        &'a self,
        request: &'a TranslationRequest,
    ) -> Pin<Box<dyn Future<Output = Result<String, TranslationError>> + Send + 'a>> {
        Box::pin(translate_http(request, self.id()))
    }
}

impl TranslationProvider for DeepLTranslationProvider {
    fn id(&self) -> TranslationProviderId {
        TranslationProviderId::DeepL
    }
    fn translate<'a>(
        &'a self,
        request: &'a TranslationRequest,
    ) -> Pin<Box<dyn Future<Output = Result<String, TranslationError>> + Send + 'a>> {
        Box::pin(translate_http(request, self.id()))
    }
}

impl TranslationProvider for LibreTranslateProvider {
    fn id(&self) -> TranslationProviderId {
        TranslationProviderId::LibreTranslate
    }
    fn translate<'a>(
        &'a self,
        request: &'a TranslationRequest,
    ) -> Pin<Box<dyn Future<Output = Result<String, TranslationError>> + Send + 'a>> {
        Box::pin(translate_http(request, self.id()))
    }
}

impl fmt::Display for TranslationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.retry_after_seconds {
            Some(seconds) => write!(f, "{}:{}", self.code, seconds),
            None => f.write_str(self.code),
        }
    }
}

impl std::error::Error for TranslationError {}

fn database_path(project_path: &Path) -> Result<PathBuf, TranslationError> {
    let project = FileSystemProjectRepository
        .open(project_path)
        .map_err(|_| err("invalid_project"))?;
    let folder = project.path.join(".workspace");
    if !folder.is_dir()
        || !folder
            .canonicalize()
            .map_err(|_| err("invalid_project"))?
            .starts_with(&project.path)
    {
        return Err(err("invalid_project"));
    }
    let database = project.path.join(DB_RELATIVE_PATH);
    if fs::symlink_metadata(&database).is_ok_and(|metadata| !metadata.file_type().is_file()) {
        return Err(err("invalid_project"));
    }
    Ok(database)
}

pub(crate) fn open(project_path: &Path) -> Result<Connection, TranslationError> {
    let mut connection = Connection::open(database_path(project_path)?)
        .map_err(|_| err("translation_storage_error"))?;
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(|_| err("translation_storage_error"))?;
    connection
        .pragma_update(None, "foreign_keys", "ON")
        .map_err(|_| err("translation_storage_error"))?;
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .map_err(|_| err("translation_storage_error"))?;
    migrate(&mut connection)?;
    Ok(connection)
}

fn migrate(connection: &mut Connection) -> Result<(), TranslationError> {
    let transaction = connection
        .transaction()
        .map_err(|_| err("translation_storage_error"))?;
    let version: i64 = transaction
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|_| err("translation_storage_error"))?;
    if version > CACHE_SCHEMA {
        return Err(err("translation_schema_unsupported"));
    }
    if version == 0 {
        transaction.execute_batch("CREATE TABLE translation_cache (cache_key TEXT PRIMARY KEY, translated_text TEXT NOT NULL, created_unix_ms INTEGER NOT NULL);\
            CREATE TABLE translation_jobs (id TEXT PRIMARY KEY, source_path TEXT NOT NULL, output_path TEXT NOT NULL, source_hash TEXT NOT NULL, source_language TEXT NOT NULL, target_language TEXT NOT NULL, status TEXT NOT NULL, error_code TEXT, retry_after_unix_ms INTEGER, last_output_hash TEXT, created_unix_ms INTEGER NOT NULL, provider TEXT NOT NULL DEFAULT 'google', provider_url TEXT NOT NULL DEFAULT '', provider_config_id TEXT NOT NULL DEFAULT '', timeout_seconds INTEGER NOT NULL DEFAULT 120, max_text_bytes INTEGER NOT NULL DEFAULT 100000);\
            CREATE TABLE translation_blocks (job_id TEXT NOT NULL REFERENCES translation_jobs(id) ON DELETE CASCADE, ordinal INTEGER NOT NULL, text TEXT NOT NULL, translated_text TEXT, state TEXT NOT NULL, PRIMARY KEY(job_id, ordinal));\
            CREATE INDEX translation_jobs_created ON translation_jobs(created_unix_ms DESC);\
            PRAGMA user_version = 6;").map_err(|_| err("translation_storage_error"))?;
    } else if version == 1 {
        transaction.execute_batch("ALTER TABLE translation_jobs ADD COLUMN retry_after_unix_ms INTEGER; ALTER TABLE translation_jobs ADD COLUMN last_output_hash TEXT; ALTER TABLE translation_jobs ADD COLUMN provider TEXT NOT NULL DEFAULT 'google'; ALTER TABLE translation_jobs ADD COLUMN provider_url TEXT NOT NULL DEFAULT ''; ALTER TABLE translation_jobs ADD COLUMN provider_config_id TEXT NOT NULL DEFAULT ''; ALTER TABLE translation_jobs ADD COLUMN timeout_seconds INTEGER NOT NULL DEFAULT 120; ALTER TABLE translation_jobs ADD COLUMN max_text_bytes INTEGER NOT NULL DEFAULT 100000; PRAGMA user_version = 6;").map_err(|_| err("translation_storage_error"))?;
    } else if version == 2 {
        transaction.execute_batch("ALTER TABLE translation_jobs ADD COLUMN last_output_hash TEXT; ALTER TABLE translation_jobs ADD COLUMN provider TEXT NOT NULL DEFAULT 'google'; ALTER TABLE translation_jobs ADD COLUMN provider_url TEXT NOT NULL DEFAULT ''; ALTER TABLE translation_jobs ADD COLUMN provider_config_id TEXT NOT NULL DEFAULT ''; ALTER TABLE translation_jobs ADD COLUMN timeout_seconds INTEGER NOT NULL DEFAULT 120; ALTER TABLE translation_jobs ADD COLUMN max_text_bytes INTEGER NOT NULL DEFAULT 100000; PRAGMA user_version = 6;").map_err(|_| err("translation_storage_error"))?;
    } else if version == 3 {
        transaction.execute_batch("ALTER TABLE translation_jobs ADD COLUMN provider TEXT NOT NULL DEFAULT 'google'; ALTER TABLE translation_jobs ADD COLUMN provider_url TEXT NOT NULL DEFAULT ''; ALTER TABLE translation_jobs ADD COLUMN provider_config_id TEXT NOT NULL DEFAULT ''; ALTER TABLE translation_jobs ADD COLUMN timeout_seconds INTEGER NOT NULL DEFAULT 120; ALTER TABLE translation_jobs ADD COLUMN max_text_bytes INTEGER NOT NULL DEFAULT 100000; PRAGMA user_version = 6;").map_err(|_| err("translation_storage_error"))?;
    } else if version == 4 {
        transaction.execute_batch("ALTER TABLE translation_jobs ADD COLUMN provider_config_id TEXT NOT NULL DEFAULT ''; ALTER TABLE translation_jobs ADD COLUMN timeout_seconds INTEGER NOT NULL DEFAULT 120; ALTER TABLE translation_jobs ADD COLUMN max_text_bytes INTEGER NOT NULL DEFAULT 100000; PRAGMA user_version = 6;").map_err(|_| err("translation_storage_error"))?;
    } else if version == 5 {
        transaction.execute_batch("ALTER TABLE translation_jobs ADD COLUMN timeout_seconds INTEGER NOT NULL DEFAULT 120; ALTER TABLE translation_jobs ADD COLUMN max_text_bytes INTEGER NOT NULL DEFAULT 100000; PRAGMA user_version = 6;").map_err(|_| err("translation_storage_error"))?;
    }
    transaction
        .commit()
        .map_err(|_| err("translation_storage_error"))
}

fn err(code: &'static str) -> TranslationError {
    TranslationError {
        code,
        retry_after_seconds: None,
    }
}
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}
fn retry_after_seconds(value: &str) -> Option<u64> {
    if let Ok(seconds) = value.trim().parse::<u64>() {
        return Some(seconds.min(86_400));
    }
    let parts: Vec<_> = value.trim().split_ascii_whitespace().collect();
    if parts.len() != 6 || !parts[0].ends_with(',') || parts[5] != "GMT" {
        return None;
    }
    let day: i64 = parts[1].parse().ok()?;
    let month = match parts[2] {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year: i64 = parts[3].parse().ok()?;
    let mut clock = parts[4].split(':');
    let hour: i64 = clock.next()?.parse().ok()?;
    let minute: i64 = clock.next()?.parse().ok()?;
    let second: i64 = clock.next()?.parse().ok()?;
    if clock.next().is_some() || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60
    {
        return None;
    }
    let adjusted_year = year - i64::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let year_of_era = adjusted_year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let timestamp =
        (era * 146097 + day_of_era - 719468) * 86_400 + hour * 3600 + minute * 60 + second;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    Some(timestamp.saturating_sub(now).clamp(0, 86_400) as u64)
}

fn decode_google_entities(value: &str) -> String {
    let characters: Vec<char> = value.chars().collect();
    let mut output = String::with_capacity(value.len());
    let mut index = 0;
    while index < characters.len() {
        if characters[index] == '&' {
            let end = (index + 1..characters.len().min(index + 16))
                .find(|position| characters[*position] == ';');
            if let Some(end) = end {
                let entity: String = characters[index + 1..end].iter().collect();
                let decoded = match entity.as_str() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" | "#39" => Some('\''),
                    _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                        u32::from_str_radix(&entity[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                    }
                    _ if entity.starts_with('#') => {
                        entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                    }
                    _ => None,
                };
                if let Some(decoded) = decoded {
                    output.push(decoded);
                    index = end + 1;
                    continue;
                }
            }
        }
        output.push(characters[index]);
        index += 1;
    }
    output
}
fn cache_key(request: &TranslationRequest) -> String {
    let mut digest = Sha256::new();
    let source_language = request.source_language.trim().to_ascii_lowercase();
    let target_language = request.target_language.trim().to_ascii_lowercase();
    for value in [
        request.provider.as_str(),
        source_language.as_str(),
        target_language.as_str(),
        request.text.as_str(),
    ] {
        digest.update((value.len() as u64).to_be_bytes());
        digest.update(value.as_bytes());
    }
    if request.provider == TranslationProviderId::LibreTranslate {
        let url = request.provider_url.trim();
        digest.update((url.len() as u64).to_be_bytes());
        digest.update(url.as_bytes());
        digest.update((request.provider_config_id.len() as u64).to_be_bytes());
        digest.update(request.provider_config_id.as_bytes());
    }
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn clear_cache(project_path: &Path) -> Result<(), TranslationError> {
    open(project_path)?
        .execute("DELETE FROM translation_cache", [])
        .map_err(|_| err("translation_storage_error"))?;
    Ok(())
}

pub fn get_cached(
    project_path: &Path,
    request: &TranslationRequest,
) -> Result<Option<String>, TranslationError> {
    let connection = open(project_path)?;
    connection
        .query_row(
            "SELECT translated_text FROM translation_cache WHERE cache_key=?1",
            [cache_key(request)],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| err("translation_storage_error"))
}

pub fn save_cached(
    project_path: &Path,
    request: &TranslationRequest,
    translated_text: &str,
) -> Result<(), TranslationError> {
    open(project_path)?.execute("INSERT INTO translation_cache(cache_key, translated_text, created_unix_ms) VALUES (?1, ?2, ?3) ON CONFLICT(cache_key) DO UPDATE SET translated_text=excluded.translated_text, created_unix_ms=excluded.created_unix_ms", params![cache_key(request), translated_text, now_ms()]).map_err(|_| err("translation_storage_error"))?;
    Ok(())
}

pub fn source_hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn split_markdown(text: &str, max_chars: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let limit = max_chars.max(1);
    let mut blocks = Vec::new();
    let mut current = String::new();
    let mut in_fence = false;
    for line in text.split_inclusive('\n') {
        let fence = line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~");
        if !in_fence && !fence && line.chars().count() > limit {
            if !current.is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
            let mut fragment = String::new();
            for character in line.chars() {
                fragment.push(character);
                if fragment.chars().count() >= limit {
                    blocks.push(std::mem::take(&mut fragment));
                }
            }
            if !fragment.is_empty() {
                current.push_str(&fragment);
            }
            continue;
        }
        current.push_str(line);
        if fence {
            in_fence = !in_fence;
        }
        if !in_fence && (line.trim().is_empty() || current.chars().count() >= limit) {
            blocks.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }
    if blocks.is_empty() {
        blocks.push(text.to_string());
    }
    blocks
}

pub fn create_job(
    project_path: &Path,
    job: &NewTranslationJob<'_>,
) -> Result<TranslationJob, TranslationError> {
    if job.id.is_empty()
        || job.source_path.is_empty()
        || job.output_path.is_empty()
        || job.source_language.is_empty()
        || job.target_language.is_empty()
    {
        return Err(err("translation_invalid_request"));
    }
    let blocks = split_markdown(job.source, job.block_size.clamp(1, 10_000));
    let hash = source_hash(job.source);
    let connection = open(project_path)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(|_| err("translation_storage_error"))?;
    transaction.execute("INSERT INTO translation_jobs(id,source_path,output_path,source_hash,source_language,target_language,status,error_code,created_unix_ms,provider,provider_url,provider_config_id,timeout_seconds,max_text_bytes) VALUES (?1,?2,?3,?4,?5,?6,'queued',NULL,?7,?8,?9,?10,?11,?12)", params![job.id, job.source_path, job.output_path, hash, job.source_language, job.target_language, now_ms(), job.provider.as_str(), job.provider_url, job.provider_config_id, job.timeout_seconds, job.max_text_bytes]).map_err(|_| err("translation_storage_error"))?;
    for (ordinal, text) in blocks.iter().enumerate() {
        let is_whitespace = text.trim().is_empty()
            || text.trim().starts_with("```")
            || text.trim().starts_with("~~~");
        transaction.execute("INSERT INTO translation_blocks(job_id,ordinal,text,translated_text,state) VALUES (?1,?2,?3,?4,?5)", params![job.id, ordinal as i64, text, if is_whitespace { Some(text.as_str()) } else { None }, if is_whitespace { "done" } else { "pending" }]).map_err(|_| err("translation_storage_error"))?;
    }
    transaction
        .commit()
        .map_err(|_| err("translation_storage_error"))?;
    get_job(project_path, job.id)?.ok_or_else(|| err("translation_storage_error"))
}

pub fn get_job(project_path: &Path, id: &str) -> Result<Option<TranslationJob>, TranslationError> {
    let connection = open(project_path)?;
    let mut job = connection.query_row("SELECT j.id,j.source_path,j.output_path,j.source_hash,j.source_language,j.target_language,j.provider,j.provider_config_id,j.provider_url,j.timeout_seconds,j.max_text_bytes,j.status,j.error_code,j.retry_after_unix_ms,j.last_output_hash,j.created_unix_ms,(SELECT COUNT(*) FROM translation_blocks b WHERE b.job_id=j.id),(SELECT COUNT(*) FROM translation_blocks b WHERE b.job_id=j.id AND b.state='done'),(SELECT COUNT(*) FROM translation_blocks b WHERE b.job_id=j.id AND b.state='failed') FROM translation_jobs j WHERE j.id=?1", [id], |r| Ok(TranslationJob { id:r.get(0)?, source_path:r.get(1)?, output_path:r.get(2)?, source_hash:r.get(3)?, source_language:r.get(4)?, target_language:r.get(5)?, provider:match r.get::<_,String>(6)?.as_str() { "deepl" => TranslationProviderId::DeepL, "libretranslate" => TranslationProviderId::LibreTranslate, _ => TranslationProviderId::Google }, provider_config_id:r.get(7)?, provider_url:r.get(8)?, timeout_seconds:r.get(9)?, max_text_bytes:r.get(10)?, status:r.get(11)?, error_code:r.get(12)?, retry_after_unix_ms:r.get(13)?, last_output_hash:r.get(14)?, created_unix_ms:r.get(15)?, total_blocks:r.get::<_,i64>(16)? as usize, completed_blocks:r.get::<_,i64>(17)? as usize, failed_blocks:r.get::<_,i64>(18)? as usize, failed_block_ordinals:Vec::new() })).optional().map_err(|_| err("translation_storage_error"))?;
    if let Some(job) = job.as_mut() {
        let mut statement = connection.prepare("SELECT ordinal FROM translation_blocks WHERE job_id=?1 AND state='failed' ORDER BY ordinal").map_err(|_| err("translation_storage_error"))?;
        job.failed_block_ordinals = statement
            .query_map([id], |row| row.get::<_, i64>(0))
            .map_err(|_| err("translation_storage_error"))?
            .map(|row| {
                row.map(|ordinal| ordinal as usize)
                    .map_err(|_| err("translation_storage_error"))
            })
            .collect::<Result<Vec<_>, _>>()?;
    }
    Ok(job)
}

pub fn list_jobs(project_path: &Path) -> Result<Vec<TranslationJob>, TranslationError> {
    let connection = open(project_path)?;
    let mut statement = connection
        .prepare("SELECT id FROM translation_jobs ORDER BY created_unix_ms DESC LIMIT 50")
        .map_err(|_| err("translation_storage_error"))?;
    let ids = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|_| err("translation_storage_error"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| err("translation_storage_error"))?;
    ids.iter()
        .map(|id| get_job(project_path, id)?.ok_or_else(|| err("translation_storage_error")))
        .collect()
}

pub fn next_block(
    project_path: &Path,
    job_id: &str,
    retry_failed: bool,
    retry_ordinal: Option<usize>,
) -> Result<Option<TranslationBlock>, TranslationError> {
    let connection = open(project_path)?;
    if let Some(ordinal) = retry_ordinal {
        return connection.query_row("SELECT ordinal,text,translated_text,state FROM translation_blocks WHERE job_id=?1 AND ordinal=?2 AND state='failed'", params![job_id,ordinal as i64], |r| Ok(TranslationBlock { ordinal:r.get::<_,i64>(0)? as usize,text:r.get(1)?,translated_text:r.get(2)?,failed:true })).optional().map_err(|_| err("translation_storage_error"));
    }
    let state = if retry_failed { "failed" } else { "pending" };
    connection.query_row("SELECT ordinal,text,translated_text,state FROM translation_blocks WHERE job_id=?1 AND state=?2 ORDER BY ordinal LIMIT 1", params![job_id,state], |r| Ok(TranslationBlock { ordinal:r.get::<_,i64>(0)? as usize,text:r.get(1)?,translated_text:r.get(2)?,failed:r.get::<_,String>(3)?=="failed" })).optional().map_err(|_| err("translation_storage_error"))
}

pub fn set_job_status(
    project_path: &Path,
    job_id: &str,
    status: &str,
    error_code: Option<&str>,
) -> Result<(), TranslationError> {
    if ![
        "queued",
        "running",
        "paused",
        "cancelled",
        "completed",
        "partial",
        "quota_paused",
        "source_changed",
    ]
    .contains(&status)
    {
        return Err(err("translation_invalid_state"));
    }
    open(project_path)?
        .execute(
            "UPDATE translation_jobs SET status=?2,error_code=?3 WHERE id=?1",
            params![job_id, status, error_code],
        )
        .map_err(|_| err("translation_storage_error"))?;
    Ok(())
}

pub fn delete_job(project_path: &Path, job_id: &str) -> Result<(), TranslationError> {
    open(project_path)?
        .execute("DELETE FROM translation_jobs WHERE id=?1", [job_id])
        .map_err(|_| err("translation_storage_error"))?;
    Ok(())
}

pub fn set_retry_after(
    project_path: &Path,
    job_id: &str,
    seconds: u64,
) -> Result<(), TranslationError> {
    let retry_at = now_ms().saturating_add(seconds.min(86_400) as i64 * 1000);
    open(project_path)?
        .execute(
            "UPDATE translation_jobs SET retry_after_unix_ms=?2 WHERE id=?1",
            params![job_id, retry_at],
        )
        .map_err(|_| err("translation_storage_error"))?;
    Ok(())
}

pub fn clear_retry_after(project_path: &Path, job_id: &str) -> Result<(), TranslationError> {
    open(project_path)?
        .execute(
            "UPDATE translation_jobs SET retry_after_unix_ms=NULL WHERE id=?1",
            [job_id],
        )
        .map_err(|_| err("translation_storage_error"))?;
    Ok(())
}

pub fn save_block(
    project_path: &Path,
    job_id: &str,
    ordinal: usize,
    translation: &str,
) -> Result<(), TranslationError> {
    open(project_path)?.execute("UPDATE translation_blocks SET translated_text=?3,state='done' WHERE job_id=?1 AND ordinal=?2 AND state IN ('pending','failed')", params![job_id,ordinal as i64,translation]).map_err(|_| err("translation_storage_error"))?;
    Ok(())
}

pub fn fail_block(
    project_path: &Path,
    job_id: &str,
    ordinal: usize,
    code: &str,
) -> Result<(), TranslationError> {
    let connection = open(project_path)?;
    connection.execute("UPDATE translation_blocks SET state='failed' WHERE job_id=?1 AND ordinal=?2 AND state='pending'", params![job_id,ordinal as i64]).map_err(|_| err("translation_storage_error"))?;
    connection
        .execute(
            "UPDATE translation_jobs SET error_code=?2 WHERE id=?1",
            params![job_id, code],
        )
        .map_err(|_| err("translation_storage_error"))?;
    Ok(())
}

pub fn set_output_hash(
    project_path: &Path,
    job_id: &str,
    hash: &str,
) -> Result<(), TranslationError> {
    open(project_path)?
        .execute(
            "UPDATE translation_jobs SET last_output_hash=?2 WHERE id=?1",
            params![job_id, hash],
        )
        .map_err(|_| err("translation_storage_error"))?;
    Ok(())
}

pub fn sync_job_output(project_path: &Path, job_id: &str) -> Result<String, TranslationError> {
    let job = get_job(project_path, job_id)?.ok_or_else(|| err("translation_job_not_found"))?;
    let current = read_document(project_path, &job.output_path)
        .map_err(|_| err("translation_output_error"))?;
    let rendered = translated_document(project_path, job_id)?;
    let current_hash = source_hash(&current.content);
    let current_matches_record = job.last_output_hash.as_deref() == Some(&current_hash);
    if !current_matches_record && current.content != rendered {
        return Err(err("translation_output_conflict"));
    }
    if current.content != rendered {
        write_document(
            project_path,
            &job.output_path,
            Some(&current.content),
            &rendered,
        )
        .map_err(|error| match error {
            DocumentError::Conflict => err("translation_output_conflict"),
            _ => err("translation_output_error"),
        })?;
    }
    let rendered_hash = source_hash(&rendered);
    if job.last_output_hash.as_deref() != Some(&rendered_hash) {
        set_output_hash(project_path, job_id, &rendered_hash)?;
    }
    Ok(rendered)
}

pub fn translated_document(project_path: &Path, job_id: &str) -> Result<String, TranslationError> {
    let connection = open(project_path)?;
    let mut statement = connection.prepare("SELECT ordinal,text,translated_text,state FROM translation_blocks WHERE job_id=?1 ORDER BY ordinal").map_err(|_| err("translation_storage_error"))?;
    let rows = statement
        .query_map([job_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(|_| err("translation_storage_error"))?;
    let mut output = String::new();
    let mut partial = false;
    for row in rows {
        let (ordinal, _source, translated, state) =
            row.map_err(|_| err("translation_storage_error"))?;
        if state == "done" {
            output.push_str(translated.as_deref().unwrap_or_default());
        } else {
            partial = true;
            output.push_str(&format!(
                "<!-- Translation block {} is {} -->\n\n",
                ordinal + 1,
                state
            ));
        }
    }
    if partial {
        output.insert_str(
            0,
            "<!-- Partial translation: unfinished blocks are marked below. -->\n\n",
        );
    }
    Ok(output)
}

pub async fn translate(request: &TranslationRequest) -> Result<String, TranslationError> {
    match request.provider {
        TranslationProviderId::Google => translate_with(&GoogleTranslationProvider, request).await,
        TranslationProviderId::DeepL => translate_with(&DeepLTranslationProvider, request).await,
        TranslationProviderId::LibreTranslate => {
            translate_with(&LibreTranslateProvider, request).await
        }
    }
}

pub async fn translate_with(
    provider: &impl TranslationProvider,
    request: &TranslationRequest,
) -> Result<String, TranslationError> {
    if provider.id() != request.provider
        || (request.provider != TranslationProviderId::LibreTranslate
            && request.api_key.trim().is_empty())
        || request.text.trim().is_empty()
        || request.max_text_bytes == 0
        || request.max_text_bytes > 1_000_000
        || request.text.len() > request.max_text_bytes as usize
        || request.target_language.trim().is_empty()
    {
        return Err(err("translation_invalid_request"));
    }
    provider.translate(request).await
}

pub async fn check_connection(
    provider: TranslationProviderId,
    api_key: &str,
    provider_url: &str,
    timeout_seconds: u16,
) -> Result<Vec<TranslationLanguage>, TranslationError> {
    if provider != TranslationProviderId::LibreTranslate && api_key.trim().is_empty() {
        return Err(err("translation_auth_error"));
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(u64::from(
            timeout_seconds.clamp(1, 600),
        )))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| err("translation_network_error"))?;
    let response =
        match provider {
            TranslationProviderId::Google => client
                .get("https://translation.googleapis.com/language/translate/v2/languages?target=en")
                .header("x-goog-api-key", api_key.trim())
                .send()
                .await,
            TranslationProviderId::DeepL => {
                let endpoint = if api_key.trim().ends_with(":fx") {
                    "https://api-free.deepl.com/v2/languages?type=target"
                } else {
                    "https://api.deepl.com/v2/languages?type=target"
                };
                client
                    .get(endpoint)
                    .header(
                        "authorization",
                        format!("DeepL-Auth-Key {}", api_key.trim()),
                    )
                    .send()
                    .await
            }
            TranslationProviderId::LibreTranslate => {
                client
                    .get(libretranslate_endpoint(provider_url, "languages")?)
                    .send()
                    .await
            }
        }
        .map_err(|_| err("translation_network_error"))?;
    if response.status().is_success() {
        if provider == TranslationProviderId::LibreTranslate {
            let languages: serde_json::Value = response
                .json()
                .await
                .map_err(|_| err("translation_provider_error"))?;
            let rows = languages
                .as_array()
                .ok_or_else(|| err("translation_provider_error"))?;
            return rows
                .iter()
                .map(|row| {
                    let code = row
                        .get("code")
                        .and_then(serde_json::Value::as_str)
                        .filter(|v| !v.is_empty())
                        .ok_or_else(|| err("translation_provider_error"))?;
                    let name = row
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or(code);
                    Ok(TranslationLanguage {
                        code: code.to_string(),
                        name: name.to_string(),
                    })
                })
                .collect();
        }
        Ok(Vec::new())
    } else {
        let status = response.status().as_u16();
        Err(TranslationError {
            code: match (provider, status) {
                (_, 401) => "translation_auth_error",
                (TranslationProviderId::Google, 403) => "translation_quota_or_permission",
                (TranslationProviderId::DeepL, 403) => "translation_auth_error",
                (_, 429) => "translation_quota",
                _ => "translation_provider_error",
            },
            retry_after_seconds: response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(retry_after_seconds),
        })
    }
}

async fn translate_http(
    request: &TranslationRequest,
    provider: TranslationProviderId,
) -> Result<String, TranslationError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(
            if provider == TranslationProviderId::LibreTranslate {
                u64::from(request.timeout_seconds.clamp(1, 600))
            } else {
                45
            },
        ))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| err("translation_network_error"))?;
    let response = match provider {
        TranslationProviderId::Google => {
            let mut body = serde_json::json!({"q": request.text, "target": request.target_language, "format": "text"});
            if request.source_language != "auto" { body["source"] = request.source_language.clone().into(); }
            client.post(GOOGLE_ENDPOINT).header("x-goog-api-key", request.api_key.trim()).json(&body).send().await
        }
        TranslationProviderId::DeepL => {
            let free = request.api_key.trim().ends_with(":fx");
            let mut body = serde_json::json!({"text": [request.text], "target_lang": request.target_language.to_ascii_uppercase()});
            if request.source_language != "auto" { body["source_lang"] = request.source_language.to_ascii_uppercase().into(); }
            client.post(if free { DEEPL_FREE_ENDPOINT } else { DEEPL_PAID_ENDPOINT }).header("authorization",format!("DeepL-Auth-Key {}",request.api_key.trim())).json(&body).send().await
        }
        TranslationProviderId::LibreTranslate => client
            .post(libretranslate_endpoint(&request.provider_url, "translate")?)
            .json(&libretranslate_request_body(request))
            .send()
            .await,
    }.map_err(|_| err("translation_network_error"))?;
    let retry_after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(retry_after_seconds);
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let code = match (provider, status) {
            (_, 429) | (TranslationProviderId::DeepL, 456) => "translation_quota",
            (_, 401) => "translation_auth_error",
            (TranslationProviderId::DeepL, 403) => "translation_auth_error",
            (TranslationProviderId::Google, 403) => "translation_quota_or_permission",
            (_, 400) => "translation_invalid_request",
            _ => "translation_provider_error",
        };
        return Err(TranslationError {
            code,
            retry_after_seconds: retry_after,
        });
    }
    let json: serde_json::Value = response
        .json()
        .await
        .map_err(|_| err("translation_provider_error"))?;
    let value = match provider {
        TranslationProviderId::Google => json.pointer("/data/translations/0/translatedText"),
        TranslationProviderId::DeepL => json.pointer("/translations/0/text"),
        TranslationProviderId::LibreTranslate => json.pointer("/translatedText"),
    }
    .and_then(serde_json::Value::as_str)
    .ok_or_else(|| err("translation_provider_error"))?;
    Ok(if provider == TranslationProviderId::Google {
        decode_google_entities(value)
    } else {
        value.to_string()
    })
}

fn libretranslate_endpoint(base: &str, endpoint: &str) -> Result<String, TranslationError> {
    if !crate::settings::is_valid_libretranslate_url(base) {
        return Err(err("translation_invalid_endpoint"));
    }
    let mut url =
        reqwest::Url::parse(base.trim()).map_err(|_| err("translation_invalid_endpoint"))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(err("translation_invalid_endpoint"));
    }
    let base_path = url.path().trim_end_matches('/');
    let path = if base_path.is_empty() {
        format!("/{endpoint}")
    } else {
        format!("{base_path}/{endpoint}")
    };
    url.set_path(&path);
    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        clear_cache, create_job, decode_google_entities, get_cached, get_job,
        libretranslate_endpoint, libretranslate_request_body, list_jobs, next_block,
        retry_after_seconds, save_block, save_cached, set_output_hash, source_hash, split_markdown,
        sync_job_output, translate_with, translated_document, LibreTranslateProvider,
        NewTranslationJob, TranslationError, TranslationProvider, TranslationProviderId,
        TranslationRequest, CACHE_SCHEMA, DB_RELATIVE_PATH,
    };
    use crate::documents::{read_document, write_document};
    use crate::project::{FileSystemProjectRepository, ProjectRepository};
    use rusqlite::Connection;
    use std::fs;
    use std::future::Future;
    use std::path::PathBuf;
    use std::pin::Pin;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    use std::task::{Context, Poll, Waker};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirectory(PathBuf);
    impl TempDirectory {
        fn new() -> Self {
            let id = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "tworkspace-translation-{}-{id}",
                std::process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct MockProvider {
        cancelled: Arc<AtomicBool>,
        should_fail: bool,
    }
    struct CancellationFuture(Arc<AtomicBool>);
    impl Future for CancellationFuture {
        type Output = Result<String, TranslationError>;
        fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
            Poll::Pending
        }
    }
    impl Drop for CancellationFuture {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    impl TranslationProvider for MockProvider {
        fn id(&self) -> TranslationProviderId {
            TranslationProviderId::Google
        }
        fn translate<'a>(
            &'a self,
            _: &'a TranslationRequest,
        ) -> Pin<Box<dyn Future<Output = Result<String, TranslationError>> + Send + 'a>> {
            if self.should_fail {
                Box::pin(std::future::ready(Err(TranslationError {
                    code: "translation_quota",
                    retry_after_seconds: Some(30),
                })))
            } else {
                Box::pin(CancellationFuture(Arc::clone(&self.cancelled)))
            }
        }
    }
    fn ready<T>(future: impl Future<Output = T>) -> T {
        let mut context = Context::from_waker(Waker::noop());
        let mut future = Box::pin(future);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("mock should be ready"),
        }
    }

    #[test]
    fn hash_is_stable_and_content_sensitive() {
        assert_eq!(source_hash("abc"), source_hash("abc"));
        assert_ne!(source_hash("abc"), source_hash("abd"));
    }
    #[test]
    fn provider_ids_match_frontend_names() {
        assert_eq!(
            serde_json::from_str::<TranslationProviderId>("\"deepl\"").unwrap(),
            TranslationProviderId::DeepL
        );
        assert_eq!(
            serde_json::from_str::<TranslationProviderId>("\"google\"").unwrap(),
            TranslationProviderId::Google
        );
        assert_eq!(
            serde_json::from_str::<TranslationProviderId>("\"libretranslate\"").unwrap(),
            TranslationProviderId::LibreTranslate
        );
        assert_eq!(
            LibreTranslateProvider.id(),
            TranslationProviderId::LibreTranslate
        );
    }
    #[test]
    fn libretranslate_request_uses_local_plain_text_api_without_key() {
        let request = TranslationRequest {
            provider: TranslationProviderId::LibreTranslate,
            source_language: "auto".into(),
            target_language: "ko".into(),
            text: "Hello".into(),
            api_key: String::new(),
            provider_url: "http://127.0.0.1:5000".into(),
            provider_config_id: "local-default".into(),
            timeout_seconds: 120,
            max_text_bytes: 100_000,
            force: false,
        };
        let body = libretranslate_request_body(&request);
        assert_eq!(body["q"], "Hello");
        assert_eq!(body["source"], "auto");
        assert_eq!(body["target"], "ko");
        assert_eq!(body["format"], "text");
        assert!(body.get("api_key").is_none());
        assert_eq!(
            libretranslate_endpoint(&request.provider_url, "translate").unwrap(),
            "http://127.0.0.1:5000/translate"
        );
        let authenticated = TranslationRequest {
            api_key: "test-session-key".into(),
            ..request
        };
        assert_eq!(
            libretranslate_request_body(&authenticated)["api_key"],
            "test-session-key"
        );
    }
    #[test]
    fn libretranslate_url_rejects_unsafe_or_malformed_endpoints() {
        for url in [
            "",
            "file:///etc/passwd",
            "http://user:password@localhost:5000",
            "http://localhost:5000?token=secret",
            "http://localhost:5000/#fragment",
        ] {
            assert!(libretranslate_endpoint(url, "translate").is_err(), "{url}");
        }
        assert_eq!(
            libretranslate_endpoint("https://example.test/translate-api/", "languages").unwrap(),
            "https://example.test/translate-api/languages"
        );
    }
    #[test]
    fn retry_after_accepts_seconds_and_http_dates() {
        assert_eq!(retry_after_seconds("30"), Some(30));
        assert_eq!(
            retry_after_seconds("Sun, 06 Nov 1994 08:49:37 GMT"),
            Some(0)
        );
        assert_eq!(retry_after_seconds("not a date"), None);
    }
    #[test]
    fn google_entities_are_decoded_without_changing_unknown_entities() {
        assert_eq!(
            decode_google_entities("Tom &amp; &quot;Jerry&quot; &#x1F600;"),
            "Tom & \"Jerry\" 😀"
        );
        assert_eq!(decode_google_entities("&unknown;"), "&unknown;");
    }
    #[test]
    fn split_keeps_markdown_content_and_fences_together() {
        let source =
            "# Title\n\n```md\nvery long fenced block\n```\n\nParagraph one.\n\nParagraph two.\n";
        let blocks = split_markdown(source, 256);
        assert_eq!(blocks.concat(), source);
        assert!(blocks
            .iter()
            .any(|block| block.trim_start().starts_with("```")));
        let long = "x".repeat(600);
        let chunks = split_markdown(&long, 256);
        assert_eq!(chunks.concat(), long);
        assert!(chunks.iter().all(|chunk| chunk.chars().count() <= 256));
    }

    #[test]
    fn cache_is_project_local_clearable_and_keyed_by_request() {
        let temp = TempDirectory::new();
        let project = FileSystemProjectRepository.create(&temp.0, "Book").unwrap();
        let request = TranslationRequest {
            provider: TranslationProviderId::Google,
            source_language: "en".into(),
            target_language: "ru".into(),
            text: "Hello".into(),
            api_key: "session-only".into(),
            provider_url: "http://127.0.0.1:5000".into(),
            provider_config_id: String::new(),
            timeout_seconds: 45,
            max_text_bytes: 100_000,
            force: false,
        };
        save_cached(&project.path, &request, "Привет").unwrap();
        assert_eq!(
            get_cached(&project.path, &request).unwrap().as_deref(),
            Some("Привет")
        );
        let changed = TranslationRequest {
            text: "Hello!".into(),
            ..request.clone()
        };
        assert_eq!(get_cached(&project.path, &changed).unwrap(), None);
        let local_request = TranslationRequest {
            provider: TranslationProviderId::LibreTranslate,
            ..request.clone()
        };
        save_cached(&project.path, &local_request, "Привет локально").unwrap();
        let other_server = TranslationRequest {
            provider_url: "http://127.0.0.1:5001".into(),
            ..local_request.clone()
        };
        assert_eq!(get_cached(&project.path, &other_server).unwrap(), None);
        let other_config = TranslationRequest {
            provider_config_id: "another-local-config".into(),
            ..local_request.clone()
        };
        assert_eq!(get_cached(&project.path, &other_config).unwrap(), None);
        clear_cache(&project.path).unwrap();
        assert_eq!(get_cached(&project.path, &request).unwrap(), None);
    }

    #[test]
    fn successful_translation_blocks_are_persisted_and_skipped() {
        let temp = TempDirectory::new();
        let project = FileSystemProjectRepository.create(&temp.0, "Book").unwrap();
        let source = "First paragraph.\n\nSecond paragraph.\n";
        let job = create_job(
            &project.path,
            &NewTranslationJob {
                id: "job-1",
                source_path: "originals/book.md",
                output_path: "translations/book.translated.md",
                source,
                source_language: "en",
                target_language: "ru",
                provider: TranslationProviderId::LibreTranslate,
                provider_config_id: "local-default",
                provider_url: "http://127.0.0.1:5000",
                timeout_seconds: 120,
                max_text_bytes: 100_000,
                block_size: 256,
            },
        )
        .unwrap();
        assert_eq!(job.provider, TranslationProviderId::LibreTranslate);
        assert_eq!(job.provider_url, "http://127.0.0.1:5000");
        let first = next_block(&project.path, &job.id, false, None)
            .unwrap()
            .unwrap();
        save_block(&project.path, &job.id, first.ordinal, "Первый абзац.\n\n").unwrap();
        let updated = get_job(&project.path, &job.id).unwrap().unwrap();
        assert_eq!(updated.completed_blocks, 1);
        assert!(next_block(&project.path, &job.id, false, None)
            .unwrap()
            .is_some());
        assert!(translated_document(&project.path, &job.id)
            .unwrap()
            .starts_with("<!-- Partial translation:"));
    }

    #[test]
    fn translation_schema_migrates_v3_jobs_to_local_provider_fields() {
        let temp = TempDirectory::new();
        let project = FileSystemProjectRepository.create(&temp.0, "Book").unwrap();
        let database = project.path.join(DB_RELATIVE_PATH);
        let connection = Connection::open(&database).unwrap();
        connection.execute_batch("CREATE TABLE translation_cache (cache_key TEXT PRIMARY KEY, translated_text TEXT NOT NULL, created_unix_ms INTEGER NOT NULL); CREATE TABLE translation_jobs (id TEXT PRIMARY KEY, source_path TEXT NOT NULL, output_path TEXT NOT NULL, source_hash TEXT NOT NULL, source_language TEXT NOT NULL, target_language TEXT NOT NULL, status TEXT NOT NULL, error_code TEXT, retry_after_unix_ms INTEGER, last_output_hash TEXT, created_unix_ms INTEGER NOT NULL); CREATE TABLE translation_blocks (job_id TEXT NOT NULL REFERENCES translation_jobs(id) ON DELETE CASCADE, ordinal INTEGER NOT NULL, text TEXT NOT NULL, translated_text TEXT, state TEXT NOT NULL, PRIMARY KEY(job_id, ordinal)); CREATE INDEX translation_jobs_created ON translation_jobs(created_unix_ms DESC); PRAGMA user_version = 3;").unwrap();
        drop(connection);
        assert!(list_jobs(&project.path).unwrap().is_empty());
        let connection = Connection::open(database).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, CACHE_SCHEMA);
        let config_column: String = connection.query_row("SELECT dflt_value FROM pragma_table_info('translation_jobs') WHERE name='provider_config_id'", [], |row| row.get(0)).unwrap();
        assert_eq!(config_column, "''");
    }

    #[test]
    fn output_sync_recovers_a_crash_but_refuses_external_edits() {
        let temp = TempDirectory::new();
        let project = FileSystemProjectRepository.create(&temp.0, "Book").unwrap();
        let source = "First paragraph.\n\nSecond paragraph.\n";
        let job = create_job(
            &project.path,
            &NewTranslationJob {
                id: "job-output",
                source_path: "originals/book.md",
                output_path: "translations/book.translated.md",
                source,
                source_language: "en",
                target_language: "ru",
                provider: TranslationProviderId::Google,
                provider_config_id: "",
                provider_url: "",
                timeout_seconds: 45,
                max_text_bytes: 100_000,
                block_size: 256,
            },
        )
        .unwrap();
        let initial = translated_document(&project.path, &job.id).unwrap();
        write_document(&project.path, &job.output_path, None, &initial).unwrap();
        set_output_hash(&project.path, &job.id, &source_hash(&initial)).unwrap();
        let block = next_block(&project.path, &job.id, false, None)
            .unwrap()
            .unwrap();
        save_block(
            &project.path,
            &job.id,
            block.ordinal,
            "First paragraph, translated.\n\n",
        )
        .unwrap();
        // Simulate process exit after the SQLite commit but before the file write.
        let recovered = sync_job_output(&project.path, &job.id).unwrap();
        assert!(recovered.contains("First paragraph, translated."));
        assert_eq!(
            read_document(&project.path, &job.output_path)
                .unwrap()
                .content,
            recovered
        );

        let external_edit = format!("{recovered}\nUser edit\n");
        write_document(
            &project.path,
            &job.output_path,
            Some(&recovered),
            &external_edit,
        )
        .unwrap();
        assert_eq!(
            sync_job_output(&project.path, &job.id).unwrap_err().code,
            "translation_output_conflict"
        );
        assert_eq!(
            read_document(&project.path, &job.output_path)
                .unwrap()
                .content,
            external_edit
        );
    }

    #[test]
    fn mock_provider_errors_are_injectable_and_cancellation_drops_in_flight_future() {
        let request = TranslationRequest {
            provider: TranslationProviderId::Google,
            source_language: "en".into(),
            target_language: "ru".into(),
            text: "Hello".into(),
            api_key: "mock".into(),
            provider_url: "http://127.0.0.1:5000".into(),
            provider_config_id: String::new(),
            timeout_seconds: 45,
            max_text_bytes: 100_000,
            force: false,
        };
        let failure = MockProvider {
            cancelled: Arc::new(AtomicBool::new(false)),
            should_fail: true,
        };
        assert_eq!(
            ready(translate_with(&failure, &request)).unwrap_err().code,
            "translation_quota"
        );
        let limited = TranslationRequest {
            max_text_bytes: 2,
            ..request.clone()
        };
        assert_eq!(
            ready(translate_with(&failure, &limited)).unwrap_err().code,
            "translation_invalid_request"
        );
        let cancelled = Arc::new(AtomicBool::new(false));
        let pending = MockProvider {
            cancelled: Arc::clone(&cancelled),
            should_fail: false,
        };
        let in_flight = pending.translate(&request);
        drop(in_flight);
        assert!(cancelled.load(Ordering::SeqCst));
    }
}
