use crate::settings::{project_settings_path, ProjectSettings};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

pub const PROJECT_SCHEMA_VERSION: u32 = 1;
pub const PROJECT_DIRECTORIES: [&str; 6] = [
    "originals",
    "translations",
    "exports",
    "dictionary",
    ".workspace",
    ".history",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectManifest {
    pub schema_version: u32,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectSummary {
    pub path: PathBuf,
    pub manifest: ProjectManifest,
}

#[derive(Debug)]
pub enum ProjectError {
    InvalidName,
    AlreadyExists,
    NotProject,
    InvalidManifest,
    UnsupportedSchema(u32),
    MissingProjectDirectory,
    Io,
}

impl fmt::Display for ProjectError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName => formatter.write_str("invalid_name"),
            Self::AlreadyExists => formatter.write_str("already_exists"),
            Self::NotProject => formatter.write_str("not_project"),
            Self::InvalidManifest => formatter.write_str("invalid_manifest"),
            Self::UnsupportedSchema(version) => write!(formatter, "unsupported_schema:{version}"),
            Self::MissingProjectDirectory => formatter.write_str("missing_project_directory"),
            Self::Io => formatter.write_str("io_error"),
        }
    }
}

impl std::error::Error for ProjectError {}

pub trait ProjectRepository {
    fn create(&self, parent: &Path, name: &str) -> Result<ProjectSummary, ProjectError>;
    fn open(&self, path: &Path) -> Result<ProjectSummary, ProjectError>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct FileSystemProjectRepository;

impl ProjectRepository for FileSystemProjectRepository {
    fn create(&self, parent: &Path, name: &str) -> Result<ProjectSummary, ProjectError> {
        validate_project_name(name)?;
        let parent = fs::canonicalize(parent).map_err(|_| ProjectError::Io)?;
        if !parent.is_dir() {
            return Err(ProjectError::Io);
        }

        let path = parent.join(name);
        if path.exists() {
            return Err(ProjectError::AlreadyExists);
        }

        let staging_path = create_staging_directory(&parent)?;
        let manifest = ProjectManifest {
            schema_version: PROJECT_SCHEMA_VERSION,
            name: name.to_owned(),
        };
        let result = (|| {
            for directory in PROJECT_DIRECTORIES {
                fs::create_dir(staging_path.join(directory)).map_err(|_| ProjectError::Io)?;
            }
            let manifest_data =
                serde_json::to_vec_pretty(&manifest).map_err(|_| ProjectError::InvalidManifest)?;
            fs::write(staging_path.join("project.json"), manifest_data)
                .map_err(|_| ProjectError::Io)?;
            let settings_data = serde_json::to_vec_pretty(&ProjectSettings::default())
                .map_err(|_| ProjectError::InvalidManifest)?;
            fs::write(project_settings_path(&staging_path), settings_data)
                .map_err(|_| ProjectError::Io)?;
            fs::rename(&staging_path, &path).map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists || path.exists() {
                    ProjectError::AlreadyExists
                } else {
                    ProjectError::Io
                }
            })?;
            Ok(ProjectSummary {
                path: path.clone(),
                manifest,
            })
        })();

        if result.is_err() {
            let _ = fs::remove_dir_all(&staging_path);
        }
        result
    }

    fn open(&self, path: &Path) -> Result<ProjectSummary, ProjectError> {
        let path = fs::canonicalize(path).map_err(|_| ProjectError::NotProject)?;
        if !path.is_dir() {
            return Err(ProjectError::NotProject);
        }
        let manifest_path = path.join("project.json");
        validate_project_file(&path, &manifest_path).map_err(|_| ProjectError::NotProject)?;
        let manifest_data = fs::read(&manifest_path).map_err(|_| ProjectError::NotProject)?;
        let manifest: ProjectManifest =
            serde_json::from_slice(&manifest_data).map_err(|_| ProjectError::InvalidManifest)?;
        if manifest.schema_version != PROJECT_SCHEMA_VERSION {
            return Err(ProjectError::UnsupportedSchema(manifest.schema_version));
        }
        validate_project_name(&manifest.name).map_err(|_| ProjectError::InvalidManifest)?;
        for directory in PROJECT_DIRECTORIES {
            let directory_path = path.join(directory);
            let metadata = fs::symlink_metadata(&directory_path);
            if !metadata.is_ok_and(|metadata| metadata.file_type().is_dir())
                || !fs::canonicalize(&directory_path)
                    .is_ok_and(|canonical| canonical.starts_with(&path))
            {
                return Err(ProjectError::MissingProjectDirectory);
            }
        }
        let settings_path = project_settings_path(&path);
        validate_project_file(&path, &settings_path)
            .map_err(|_| ProjectError::MissingProjectDirectory)?;
        let settings_data =
            fs::read(settings_path).map_err(|_| ProjectError::MissingProjectDirectory)?;
        let settings: ProjectSettings =
            serde_json::from_slice(&settings_data).map_err(|_| ProjectError::InvalidManifest)?;
        if settings.schema_version != crate::settings::SETTINGS_SCHEMA_VERSION
            || settings
                .reader_font_size_px
                .is_some_and(|size| !(8..=48).contains(&size))
        {
            return Err(ProjectError::InvalidManifest);
        }
        Ok(ProjectSummary { path, manifest })
    }
}

fn validate_project_file(root: &Path, file: &Path) -> Result<(), ProjectError> {
    let metadata = fs::symlink_metadata(file).map_err(|_| ProjectError::Io)?;
    if !metadata.file_type().is_file()
        || !fs::canonicalize(file).is_ok_and(|canonical| canonical.starts_with(root))
    {
        return Err(ProjectError::InvalidManifest);
    }
    Ok(())
}

fn validate_project_name(name: &str) -> Result<(), ProjectError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed != name
        || name.chars().count() > 240
        || name == "."
        || name == ".."
        || name.ends_with(['.', ' '])
        || name.chars().any(|character| {
            character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
        })
    {
        return Err(ProjectError::InvalidName);
    }
    let windows_device_name = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches([' ', '.'])
        .to_ascii_uppercase();
    if matches!(
        windows_device_name.as_str(),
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
    ) {
        return Err(ProjectError::InvalidName);
    }
    let mut components = Path::new(name).components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        return Err(ProjectError::InvalidName);
    }
    Ok(())
}

fn create_staging_directory(parent: &Path) -> Result<PathBuf, ProjectError> {
    for attempt in 0..32u32 {
        let candidate = parent.join(format!(".tworkspace-{}-{attempt}.tmp", std::process::id()));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(ProjectError::Io),
        }
    }
    Err(ProjectError::Io)
}

#[cfg(test)]
mod tests {
    use super::{
        FileSystemProjectRepository, ProjectError, ProjectRepository, PROJECT_DIRECTORIES,
    };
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
            let path = std::env::temp_dir()
                .join(format!("tworkspace-test-{}-{unique}", std::process::id()));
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
    fn creates_and_reopens_empty_project() {
        let temp = TestDirectory::new();
        let repository = FileSystemProjectRepository;
        let created = repository.create(&temp.0, "Моя книга").unwrap();
        assert_eq!(created.manifest.name, "Моя книга");
        for directory in PROJECT_DIRECTORIES {
            assert!(created.path.join(directory).is_dir());
        }
        assert_eq!(repository.open(&created.path).unwrap(), created);
    }

    #[test]
    fn refuses_path_traversal_and_existing_project_names() {
        let temp = TestDirectory::new();
        let repository = FileSystemProjectRepository;
        assert!(matches!(
            repository.create(&temp.0, "../outside"),
            Err(ProjectError::InvalidName)
        ));
        repository.create(&temp.0, "Book").unwrap();
        assert!(matches!(
            repository.create(&temp.0, "Book"),
            Err(ProjectError::AlreadyExists)
        ));
    }

    #[test]
    fn rejects_malformed_and_unsupported_manifests() {
        let temp = TestDirectory::new();
        let repository = FileSystemProjectRepository;
        let malformed = temp.0.join("malformed");
        fs::create_dir(&malformed).unwrap();
        fs::write(malformed.join("project.json"), "{").unwrap();
        assert!(matches!(
            repository.open(&malformed),
            Err(ProjectError::InvalidManifest)
        ));

        let unsupported = temp.0.join("unsupported");
        fs::create_dir(&unsupported).unwrap();
        fs::write(
            unsupported.join("project.json"),
            r#"{"schema_version":99,"name":"Old"}"#,
        )
        .unwrap();
        assert!(matches!(
            repository.open(&unsupported),
            Err(ProjectError::UnsupportedSchema(99))
        ));
    }
}
