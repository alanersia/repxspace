use repxspace_core::RepositoryRecord;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CacheError {
    #[error("cache I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("cache is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported cache schema version: {0}")]
    Version(u32),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cache {
    pub schema_version: u32,
    pub saved_at: SystemTime,
    pub repositories: Vec<RepositoryRecord>,
}

impl Cache {
    #[must_use]
    pub fn new(repositories: Vec<RepositoryRecord>) -> Self {
        Self {
            schema_version: 1,
            saved_at: SystemTime::now(),
            repositories,
        }
    }
}

pub fn load(path: &Path) -> Result<Option<Cache>, CacheError> {
    if !path.exists() {
        return Ok(None);
    }
    let cache: Cache = serde_json::from_slice(&fs::read(path)?)?;
    if cache.schema_version != 1 {
        return Err(CacheError::Version(cache.schema_version));
    }
    Ok(Some(cache))
}

pub fn save(path: &Path, cache: &Cache) -> Result<(), CacheError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = temporary_path(path);
    fs::write(&temporary, serde_json::to_vec(cache)?)?;
    fs::rename(temporary, path)?;
    Ok(())
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(".tmp");
    PathBuf::from(value)
}

#[cfg(test)]
mod tests {
    use super::{Cache, CacheError, load, save};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn cache_round_trip_and_version_gate() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("cache.json");
        save(&path, &Cache::new(Vec::new())).unwrap();
        assert_eq!(load(&path).unwrap().unwrap().schema_version, 1);
        fs::write(
            &path,
            r#"{"schema_version":2,"saved_at":{"secs_since_epoch":0,"nanos_since_epoch":0},"repositories":[]}"#,
        )
        .unwrap();
        assert!(matches!(load(&path), Err(CacheError::Version(2))));
    }
}
