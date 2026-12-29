use std::fs;
use std::io::{Cursor, Write};

use sha2::{Digest, Sha256};

use super::*;
use crate::download::hex;

/// A model file as the repository carries it.
fn compressed(content: &[u8]) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(content).unwrap();
    gz.finish().unwrap()
}

fn fake_model(bytes: &[u8]) -> ModelInfo {
    let hash = hex(&Sha256::digest(bytes));
    ModelInfo {
        languages: &["xx"],
        name: "tinyasr-test",
        bytes: bytes.len() as u64,
        sha256: Box::leak(hash.into_boxed_str()),
    }
}

fn temp_dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gob-voice-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn run(
    bytes: &[u8],
    model: &ModelInfo,
    dir: &Path,
    cancel: bool,
) -> (Result<PathBuf, Error>, Vec<(u64, u64)>) {
    let mut steps = Vec::new();
    let result = download::install_from(
        Cursor::new(bytes),
        bytes.len() as u64,
        dir,
        &model.archive(),
        is_model,
        &mut |done, total| steps.push((done, total)),
        &AtomicBool::new(cancel),
    );
    (result, steps)
}

/// What is left in `dir`: only the model's folder, no archive, no half-unpacked folder.
fn left_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn installs_a_checked_model() {
    let dir = temp_dir("install");
    let bytes = compressed(b"weights");
    let model = fake_model(&bytes);
    assert_eq!(installed(&dir, &model), None);
    let (result, steps) = run(&bytes, &model, &dir, false);
    let path = result.unwrap();
    assert_eq!(path, dir.join("tinyasr-test"));
    assert_eq!(installed(&dir, &model), Some(path.clone()));
    assert_eq!(fs::read(path.join(MODEL_FILE)).unwrap(), b"weights");
    assert_eq!(steps.first(), Some(&(0, bytes.len() as u64)));
    assert_eq!(
        steps.last(),
        Some(&(bytes.len() as u64, bytes.len() as u64))
    );
    assert_eq!(left_in(&dir), ["tinyasr-test"]);
    // Installing again replaces it.
    run(&bytes, &model, &dir, false).0.unwrap();
    remove(&dir, &model).unwrap();
    assert_eq!(installed(&dir, &model), None);
    remove(&dir, &model).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_wrong_hash_is_refused() {
    let dir = temp_dir("hash");
    let bytes = compressed(b"weights");
    let model = ModelInfo {
        sha256: "00",
        ..fake_model(&bytes)
    };
    let (result, _) = run(&bytes, &model, &dir, false);
    assert!(
        matches!(&result, Err(Error::Download(e)) if e.contains("SHA-256")),
        "{result:?}"
    );
    assert_eq!(installed(&dir, &model), None);
    assert!(left_in(&dir).is_empty(), "{:?}", left_in(&dir));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cancelling_leaves_nothing() {
    let dir = temp_dir("cancel");
    let bytes = compressed(b"weights");
    let model = fake_model(&bytes);
    let (result, _) = run(&bytes, &model, &dir, true);
    assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    assert!(left_in(&dir).is_empty(), "{:?}", left_in(&dir));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_does_not_unpack_is_refused() {
    let dir = temp_dir("broken");
    let bytes = b"no gzip".to_vec();
    let model = fake_model(&bytes);
    let (result, _) = run(&bytes, &model, &dir, false);
    assert!(matches!(result, Err(Error::Download(_))), "{result:?}");
    assert!(left_in(&dir).is_empty(), "{:?}", left_in(&dir));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn models_for_every_language() {
    // The program's languages (lang/*.ftl), one model each.
    for lang in ["en", "de", "es", "fr", "ko", "ru", "zh"] {
        assert!(for_language(lang).is_some(), "{lang}");
        assert_eq!(languages().filter(|l| *l == lang).count(), 1, "{lang}");
    }
    assert_eq!(for_language("en-GB"), for_language("en"));
    assert_eq!(for_language("de"), for_language("fr"), "shared");
    assert_eq!(for_language("xx"), None);
    for m in MODELS {
        assert_eq!(m.sha256.len(), 64, "{}", m.name);
        assert!(m.archive().url.ends_with(".tzf.gz"), "{}", m.name);
    }
}

/// Network: downloads every model (about 175 MB), installs it and loads it for its languages.
#[test]
#[ignore]
fn downloads_and_loads_every_model() {
    let dir = temp_dir("download");
    std::thread::scope(|s| {
        for model in MODELS {
            let dir = &dir;
            s.spawn(move || {
                let mut last = (0, 0);
                let path = install(
                    dir,
                    model,
                    &mut |done, total| last = (done, total),
                    &AtomicBool::new(false),
                )
                .unwrap();
                assert_eq!(last, (model.bytes, model.bytes));
                assert_eq!(installed(dir, model), Some(path.clone()));
                for language in model.languages {
                    crate::recognizer::Model::load(&path, language).unwrap();
                }
            });
        }
    });
    let _ = fs::remove_dir_all(&dir);
}
