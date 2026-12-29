//! Speech models per language, from the tinyasr repository at a pinned commit, downloaded once into
//! a folder the caller chooses (the program's data folder). Every download is checked against the
//! SHA-256 pinned here before it is unpacked, and a model counts as installed only when its file
//! is there, so a broken or half-done download is never used. Some models know several languages.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::Error;
use crate::download::{self, Archive};
use crate::recognizer::MODEL_FILE;

/// The commit of the vendored tinyasr: library and models change together.
const COMMIT: &str = "8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0";

/// A speech model to download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelInfo {
    /// The program's language codes (`lang/*.ftl`) the model recognizes.
    pub languages: &'static [&'static str],
    /// The folder it is unpacked to: `tinyasr-` and the model's name in the repository.
    pub name: &'static str,
    /// Download size in bytes.
    pub bytes: u64,
    pub sha256: &'static str,
}

impl ModelInfo {
    pub fn archive(&self) -> Archive {
        let file = self.name.trim_start_matches("tinyasr-");
        Archive {
            name: self.name,
            url: format!("https://github.com/dkaraush/tinyasr/raw/{COMMIT}/models/{file}.tzf.gz"),
            bytes: self.bytes,
            sha256: self.sha256,
        }
    }
}

/// The models (sizes and SHA-256 of the files at [`COMMIT`]).
pub const MODELS: &[ModelInfo] = &[
    ModelInfo {
        languages: &["en", "ru"],
        name: "tinyasr-en-ru-uk",
        bytes: 33_400_935,
        sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
    },
    ModelInfo {
        languages: &["de", "fr"],
        name: "tinyasr-fr-de",
        bytes: 32_274_593,
        sha256: "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226",
    },
    ModelInfo {
        languages: &["es"],
        name: "tinyasr-en-es-it-pt",
        bytes: 32_201_841,
        sha256: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
    },
    ModelInfo {
        languages: &["ko"],
        name: "tinyasr-ko",
        bytes: 37_771_646,
        sha256: "90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0",
    },
    ModelInfo {
        languages: &["zh"],
        name: "tinyasr-zh",
        bytes: 37_248_441,
        sha256: "5c381dab6ed388ac485c957835e3fe0d67edaebf00c98163b0666dabab478eea",
    },
];

/// The languages there is a model for, each once, in [`MODELS`] order.
pub fn languages() -> impl Iterator<Item = &'static str> {
    MODELS.iter().flat_map(|m| m.languages).copied()
}

/// The model of a language code (`en`, `de`...; a region like `en-GB` is ignored).
pub fn for_language(language: &str) -> Option<&'static ModelInfo> {
    let base = language.split(['-', '_']).next().unwrap_or(language);
    MODELS
        .iter()
        .find(|m| m.languages.iter().any(|l| l.eq_ignore_ascii_case(base)))
}

/// The model's folder in `dir` when it is installed there.
pub fn installed(dir: &Path, model: &ModelInfo) -> Option<PathBuf> {
    let path = dir.join(model.name);
    is_model(&path).then_some(path)
}

/// Deletes the model's folder in `dir` (nothing when it is not there).
pub fn remove(dir: &Path, model: &ModelInfo) -> io::Result<()> {
    download::remove(dir, model.name)
}

/// Downloads the model into `dir`, checks it and unpacks it; returns its folder. `progress` gets
/// (bytes so far, total) as the download goes; setting `cancel` stops it and leaves nothing behind.
/// Blocks: call it from a thread of its own.
pub fn install(
    dir: &Path,
    model: &ModelInfo,
    progress: &mut dyn FnMut(u64, u64),
    cancel: &AtomicBool,
) -> Result<PathBuf, Error> {
    download::install(dir, &model.archive(), is_model, progress, cancel)
}

/// Whether `dir` holds a speech model.
fn is_model(dir: &Path) -> bool {
    dir.join(MODEL_FILE).is_file()
}

#[cfg(test)]
mod tests;
