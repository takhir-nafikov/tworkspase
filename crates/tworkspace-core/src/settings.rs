use crate::ai::{self, AiPromptTemplate, AiProviderConfig};
use crate::history::HistoryExitPolicy;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;
const MAX_RECENT_PROJECTS: usize = 10;
pub const DEFAULT_LIBRETRANSLATE_URL: &str = "http://127.0.0.1:5000";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalTranslatorConfig {
    pub id: String,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub model_label: String,
    #[serde(default = "default_translator_timeout")]
    pub timeout_seconds: u16,
    #[serde(default = "default_translator_max_text")]
    pub max_text_bytes: u32,
    #[serde(default)]
    pub request_delay_ms: u32,
}

fn default_translator_timeout() -> u16 {
    120
}
fn default_translator_max_text() -> u32 {
    100_000
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    #[default]
    Ru,
    En,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GlobalSettings {
    pub schema_version: u32,
    pub locale: Locale,
    pub theme: ThemeMode,
    pub recent_projects: Vec<PathBuf>,
    #[serde(default = "default_libretranslate_url")]
    pub libretranslate_url: String,
    #[serde(default)]
    pub local_translators: Vec<LocalTranslatorConfig>,
    #[serde(default)]
    pub ai_providers: Vec<AiProviderConfig>,
}

fn default_libretranslate_url() -> String {
    DEFAULT_LIBRETRANSLATE_URL.to_string()
}

pub fn is_valid_libretranslate_url(raw: &str) -> bool {
    if raw.trim().is_empty() || raw.len() > 2048 {
        return false;
    }
    let Ok(url) = reqwest::Url::parse(raw.trim()) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

fn valid_local_translators(configs: &[LocalTranslatorConfig]) -> bool {
    if configs.is_empty() || configs.len() > 32 {
        return false;
    }
    let mut ids = HashSet::new();
    configs.iter().all(|config| {
        !config.id.trim().is_empty()
            && config.id.len() <= 128
            && ids.insert(config.id.as_str())
            && !config.name.trim().is_empty()
            && config.name.len() <= 128
            && config.model_label.len() <= 256
            && is_valid_libretranslate_url(&config.base_url)
            && config.timeout_seconds > 0
            && config.timeout_seconds <= 600
            && config.max_text_bytes > 0
            && config.max_text_bytes <= 1_000_000
            && config.request_delay_ms <= 60_000
    })
}

impl Default for GlobalSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            locale: Locale::Ru,
            theme: ThemeMode::System,
            recent_projects: Vec::new(),
            libretranslate_url: default_libretranslate_url(),
            local_translators: vec![LocalTranslatorConfig {
                id: "local-default".into(),
                name: "Local server".into(),
                base_url: default_libretranslate_url(),
                model_label: String::new(),
                timeout_seconds: 120,
                max_text_bytes: 100_000,
                request_delay_ms: 0,
            }],
            ai_providers: Vec::new(),
        }
    }
}

impl GlobalSettings {
    pub fn remember_project(&mut self, path: PathBuf) {
        self.recent_projects.retain(|recent| recent != &path);
        self.recent_projects.insert(0, path);
        self.recent_projects.truncate(MAX_RECENT_PROJECTS);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectSettings {
    pub schema_version: u32,
    #[serde(default)]
    pub reader_font_size_px: Option<u8>,
    #[serde(default)]
    pub ai_prompts: Vec<AiPromptTemplate>,
    #[serde(default)]
    pub history_exit_policy: HistoryExitPolicy,
}

pub fn valid_project_settings(settings: &ProjectSettings) -> bool {
    settings.schema_version == SETTINGS_SCHEMA_VERSION
        && settings
            .reader_font_size_px
            .is_none_or(|size| (8..=48).contains(&size))
        && ai::validate_ai_prompts(&settings.ai_prompts)
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            reader_font_size_px: None,
            ai_prompts: Vec::new(),
            history_exit_policy: HistoryExitPolicy::default(),
        }
    }
}

#[derive(Debug)]
pub enum SettingsError {
    Io,
    Invalid,
    UnsupportedSchema(u32),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io => formatter.write_str("settings_io_error"),
            Self::Invalid => formatter.write_str("invalid_settings"),
            Self::UnsupportedSchema(version) => {
                write!(formatter, "unsupported_settings_schema:{version}")
            }
        }
    }
}

impl std::error::Error for SettingsError {}

pub fn load_global_settings(config_dir: &Path) -> Result<GlobalSettings, SettingsError> {
    let path = config_dir.join("settings.json");
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(GlobalSettings::default())
        }
        Err(_) => return Err(SettingsError::Io),
    };
    let mut settings: GlobalSettings =
        serde_json::from_slice(&data).map_err(|_| SettingsError::Invalid)?;
    if settings.schema_version != SETTINGS_SCHEMA_VERSION {
        return Err(SettingsError::UnsupportedSchema(settings.schema_version));
    }
    if settings.recent_projects.len() > MAX_RECENT_PROJECTS {
        return Err(SettingsError::Invalid);
    }
    if !is_valid_libretranslate_url(&settings.libretranslate_url) {
        settings.libretranslate_url = default_libretranslate_url();
    }
    if settings.local_translators.is_empty() {
        settings.local_translators.push(LocalTranslatorConfig {
            id: "local-default".into(),
            name: "Local server".into(),
            base_url: settings.libretranslate_url.clone(),
            model_label: String::new(),
            timeout_seconds: 120,
            max_text_bytes: 100_000,
            request_delay_ms: 0,
        });
    }
    if !valid_local_translators(&settings.local_translators)
        || !ai::validate_ai_configs(&settings.ai_providers)
    {
        return Err(SettingsError::Invalid);
    }
    Ok(settings)
}

pub fn save_global_settings(
    config_dir: &Path,
    settings: &GlobalSettings,
) -> Result<(), SettingsError> {
    if settings.schema_version != SETTINGS_SCHEMA_VERSION
        || settings.recent_projects.len() > MAX_RECENT_PROJECTS
        || !is_valid_libretranslate_url(&settings.libretranslate_url)
        || !valid_local_translators(&settings.local_translators)
        || !ai::validate_ai_configs(&settings.ai_providers)
    {
        return Err(SettingsError::Invalid);
    }
    fs::create_dir_all(config_dir).map_err(|_| SettingsError::Io)?;
    let data = serde_json::to_vec_pretty(settings).map_err(|_| SettingsError::Invalid)?;
    fs::write(config_dir.join("settings.json"), data).map_err(|_| SettingsError::Io)
}

pub fn project_settings_path(project_path: &Path) -> PathBuf {
    project_path.join(".workspace").join("settings.json")
}

pub fn load_project_settings(project_path: &Path) -> Result<ProjectSettings, SettingsError> {
    let data = fs::read(project_settings_path(project_path)).map_err(|_| SettingsError::Io)?;
    let settings: ProjectSettings =
        serde_json::from_slice(&data).map_err(|_| SettingsError::Invalid)?;
    if !valid_project_settings(&settings) {
        return Err(SettingsError::Invalid);
    }
    Ok(settings)
}

pub fn save_project_settings(
    project_path: &Path,
    settings: &ProjectSettings,
) -> Result<(), SettingsError> {
    if !valid_project_settings(settings) {
        return Err(SettingsError::Invalid);
    }
    let data = serde_json::to_vec_pretty(settings).map_err(|_| SettingsError::Invalid)?;
    fs::write(project_settings_path(project_path), data).map_err(|_| SettingsError::Io)
}

#[cfg(test)]
mod tests {
    use super::{
        is_valid_libretranslate_url, load_global_settings, load_project_settings,
        save_global_settings, save_project_settings, GlobalSettings, Locale, ProjectSettings,
        ThemeMode, DEFAULT_LIBRETRANSLATE_URL,
    };
    use crate::ai::{AiPromptCategory, AiPromptTemplate, AiProviderConfig, AiProviderKind};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "tworkspace-settings-test-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn missing_settings_use_russian_and_system_theme_defaults() {
        let temp = TestDirectory::new();
        let settings = load_global_settings(&temp.0).unwrap();
        assert_eq!(settings.locale, Locale::Ru);
        assert_eq!(settings.theme, ThemeMode::System);
    }

    #[test]
    fn older_settings_receive_default_libretranslate_url() {
        let temp = TestDirectory::new();
        fs::write(
            temp.0.join("settings.json"),
            r#"{"schema_version":1,"locale":"ru","theme":"system","recent_projects":[]}"#,
        )
        .unwrap();
        let settings = load_global_settings(&temp.0).unwrap();
        assert_eq!(settings.libretranslate_url, DEFAULT_LIBRETRANSLATE_URL);
        assert_eq!(settings.local_translators.len(), 1);
        assert_eq!(
            settings.local_translators[0].base_url,
            DEFAULT_LIBRETRANSLATE_URL
        );
    }

    #[test]
    fn invalid_libretranslate_urls_are_not_saved() {
        let temp = TestDirectory::new();
        let settings = GlobalSettings {
            libretranslate_url: "http://user:secret@localhost:5000".into(),
            ..GlobalSettings::default()
        };
        assert!(save_global_settings(&temp.0, &settings).is_err());
        assert!(is_valid_libretranslate_url(DEFAULT_LIBRETRANSLATE_URL));
    }

    #[test]
    fn global_settings_round_trip_without_losing_theme_or_locale() {
        let temp = TestDirectory::new();
        let mut settings = GlobalSettings {
            locale: Locale::En,
            theme: ThemeMode::Dark,
            ..GlobalSettings::default()
        };
        settings.remember_project(PathBuf::from("C:/Books/Novel"));
        save_global_settings(&temp.0, &settings).unwrap();
        assert_eq!(load_global_settings(&temp.0).unwrap(), settings);
    }

    #[test]
    fn ai_provider_settings_round_trip_without_api_keys() {
        let temp = TestDirectory::new();
        let mut settings = GlobalSettings::default();
        let mut provider = AiProviderConfig::new(AiProviderKind::Compatible);
        provider.id = "compatible-local".into();
        provider.name = "LM Studio".into();
        provider.base_url = "http://127.0.0.1:1234/v1".into();
        provider.model = "local-model".into();
        settings.ai_providers.push(provider.clone());
        save_global_settings(&temp.0, &settings).unwrap();
        let raw = fs::read_to_string(temp.0.join("settings.json")).unwrap();
        assert!(!raw.contains("api_key"));
        assert!(!raw.contains("sk-"));
        let loaded = load_global_settings(&temp.0).unwrap();
        assert_eq!(loaded.ai_providers, vec![provider]);
    }

    #[test]
    fn project_prompts_round_trip_and_reject_unknown_variables() {
        let temp = TestDirectory::new();
        fs::create_dir(temp.0.join(".workspace")).unwrap();
        let prompt = AiPromptTemplate {
            id: "translate-default".into(),
            name: "Translate".into(),
            instruction: "Translate into {{target_language}}: {{selected_text}}".into(),
            category: AiPromptCategory::Translation,
            use_dictionary: true,
            include_context: false,
            show_in_context_menu: true,
        };
        let settings = ProjectSettings {
            schema_version: 1,
            reader_font_size_px: None,
            ai_prompts: vec![prompt.clone()],
            history_exit_policy: Default::default(),
        };
        save_project_settings(&temp.0, &settings).unwrap();
        assert_eq!(load_project_settings(&temp.0).unwrap(), settings);
        let invalid = ProjectSettings {
            ai_prompts: vec![AiPromptTemplate {
                instruction: "{{selected_text}} {{unknown}}".into(),
                ..prompt
            }],
            ..settings
        };
        assert!(save_project_settings(&temp.0, &invalid).is_err());
    }

    #[test]
    fn older_project_settings_without_prompts_are_supported() {
        let temp = TestDirectory::new();
        fs::create_dir(temp.0.join(".workspace")).unwrap();
        fs::write(
            temp.0.join(".workspace").join("settings.json"),
            r#"{"schema_version":1,"reader_font_size_px":null}"#,
        )
        .unwrap();
        assert!(load_project_settings(&temp.0)
            .unwrap()
            .ai_prompts
            .is_empty());
    }
}
