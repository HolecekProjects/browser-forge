//! Loading: strict YAML parsing from the embedded copy or from a directory.

use crate::model::{BrowsersFile, Catalog, Category, ExtensionsFile, PresetsFile, SafetyFile};
use serde::de::DeserializeOwned;
use std::path::Path;

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded.rs"));
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("{file}: {message}")]
    Yaml { file: String, message: String },
    #[error("{path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

/// Raw file contents of a catalog, before parsing.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    pub browsers: String,
    pub presets: String,
    pub extensions: String,
    pub safety: String,
    /// `(file name, content)`, sorted by file name like `sorted(glob("*.yaml"))` in Python.
    pub features: Vec<(String, String)>,
}

impl Sources {
    pub fn embedded() -> Self {
        Self {
            browsers: embedded::BROWSERS.into(),
            presets: embedded::PRESETS.into(),
            extensions: embedded::EXTENSIONS.into(),
            safety: embedded::SAFETY.into(),
            features: embedded::FEATURES
                .iter()
                .map(|(n, c)| ((*n).into(), (*c).into()))
                .collect(),
        }
    }

    pub fn from_dir(dir: &Path) -> Result<Self, LoadError> {
        let io_err = |p: &Path, source| LoadError::Io {
            path: p.display().to_string(),
            source,
        };
        let read = |p: std::path::PathBuf| std::fs::read_to_string(&p).map_err(|e| io_err(&p, e));
        let mut features = Vec::new();
        let fdir = dir.join("features");
        for entry in std::fs::read_dir(&fdir).map_err(|e| io_err(&fdir, e))? {
            let path = entry.map_err(|e| io_err(&fdir, e))?.path();
            if path.extension().is_some_and(|e| e == "yaml") {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                features.push((name, read(path)?));
            }
        }
        features.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(Self {
            browsers: read(dir.join("browsers.yaml"))?,
            presets: read(dir.join("presets.yaml"))?,
            extensions: read(dir.join("extensions.yaml"))?,
            safety: read(dir.join("safety.yaml"))?,
            features,
        })
    }

    pub fn parse(&self) -> Result<Catalog, LoadError> {
        let mut categories = Vec::new();
        for (name, text) in &self.features {
            let mut cat: Category = parse_strict(name, text)?;
            cat.file = name.clone();
            categories.push(cat);
        }
        Ok(Catalog {
            browsers: parse_strict::<BrowsersFile>("browsers.yaml", &self.browsers)?,
            categories,
            presets: parse_strict::<PresetsFile>("presets.yaml", &self.presets)?,
            extensions: parse_strict::<ExtensionsFile>("extensions.yaml", &self.extensions)?,
            safety: parse_strict::<SafetyFile>("safety.yaml", &self.safety)?,
        })
    }
}

/// Parses YAML and rejects duplicate mapping keys (YAML would silently keep the last one).
///
/// Going through `serde_yaml::Value` first is what turns duplicates into an error: its mapping
/// deserializer refuses a key it has already seen.
pub fn parse_strict<T: DeserializeOwned>(file: &str, text: &str) -> Result<T, LoadError> {
    let err = |e: serde_yaml::Error| LoadError::Yaml {
        file: file.into(),
        message: e.to_string(),
    };
    let value: serde_yaml::Value = serde_yaml::from_str(text).map_err(err)?;
    serde_yaml::from_value(value).map_err(err)
}

impl Catalog {
    /// The catalog compiled into the binary.
    pub fn embedded() -> Result<Self, LoadError> {
        Sources::embedded().parse()
    }

    /// A catalog directory on disk (`browsers.yaml`, `features/`, ...), e.g. for `--catalog`.
    pub fn from_dir(dir: &Path) -> Result<Self, LoadError> {
        Sources::from_dir(dir)?.parse()
    }
}
