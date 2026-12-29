//! Offline speech recognition with tinyasr (`vendor/tinyasr`, pure Rust, built in). Push to talk:
//! [`Recognizer::feed`] keeps the audio while the button is held, [`Recognizer::finish`] decodes
//! it once, leaning towards the phrases it was made with, and returns the text. Which phrase that
//! text means is up to the caller (`matcher`).

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use crate::{Error, matcher};

/// The model file in a model's folder.
pub(crate) const MODEL_FILE: &str = "model.tzf";

/// How strongly decoding leans towards the phrases (added per token, in log-probability).
/// Measured with 12 English and 12 Russian commands (`speech_bench`, a person with an accent on a
/// quiet headset and synthetic voices): 2 misses many more commands, 4 turns some into others.
const PHRASE_SCORE: f32 = 3.0;

/// The most phrases tinyasr leans towards at once (it ignores the rest).
const MAX_PHRASES: usize = 64;

/// Hypotheses kept while decoding (tinyasr's default).
const BEAM: usize = tinyasr::DEFAULT_BEAM;

/// Silence added before and after the audio, 0.5 s each (16 kHz). A short command cut close to its
/// first and last sound is misheard more often without it.
static PADDING: [f32; 8_000] = [0.0; 8_000];

/// Silero VAD (MIT), which tinyasr finds the speech in the audio with.
const VAD: &[u8] = include_bytes!("silero_vad.onnx.gz");

/// A loaded speech model and the language to recognize; about 70 MB in memory.
#[derive(Clone)]
pub struct Model {
    models: Arc<tinyasr::Models>,
    language: String,
}

impl Model {
    /// Loads the model in `dir` for `language` (`en`, `de`...).
    pub fn load(dir: &Path, language: &str) -> Result<Self, Error> {
        let path = dir.join(MODEL_FILE);
        let asr =
            std::fs::read(&path).map_err(|e| Error::Model(format!("{}: {e}", path.display())))?;
        let mut vad = Vec::new();
        flate2::read::GzDecoder::new(VAD)
            .read_to_end(&mut vad)
            .map_err(|e| Error::Model(format!("voice detector: {e}")))?;
        // One thread per decode (the default): a phrase decodes in a fraction of its length, and
        // the game keeps the other cores.
        let models = tinyasr::Models::load(tinyasr::Files {
            asr: &asr,
            vad: &vad,
        })
        .map_err(|e| Error::Model(format!("{}: {e}", path.display())))?;
        // Says now, not at the first command, that the model does not have the language.
        tinyasr::Transcription::new(&models, language, BEAM).map_err(Error::Model)?;
        Ok(Self {
            models: Arc::new(models),
            language: language.to_string(),
        })
    }

    /// A recognizer for one utterance, leaning towards `phrases`.
    pub fn recognizer(&self, phrases: Vec<String>) -> Recognizer {
        Recognizer {
            model: self.clone(),
            phrases,
            samples: Vec::new(),
        }
    }
}

/// One utterance.
pub struct Recognizer {
    model: Model,
    phrases: Vec<String>,
    samples: Vec<f32>,
}

impl Recognizer {
    /// Adds 16 kHz mono audio.
    pub fn feed(&mut self, samples: &[i16]) {
        self.samples
            .extend(samples.iter().map(|&s| f32::from(s) / 32768.0));
    }

    /// Decodes the audio fed so far; empty when there was no speech in it.
    pub fn finish(&mut self) -> String {
        let samples = std::mem::take(&mut self.samples);
        if self.phrases.len() <= MAX_PHRASES {
            return self.decode(&samples, &self.phrases);
        }
        // More phrases than fit: what it sounds like without any picks those that matter.
        let heard = self.decode(&samples, &[]);
        let closest = matcher::closest(&heard, &self.phrases, MAX_PHRASES);
        self.decode(&samples, &closest)
    }

    fn decode(&self, samples: &[f32], phrases: &[String]) -> String {
        let model = &self.model;
        let Ok(mut decoding) = tinyasr::Transcription::new(&model.models, &model.language, BEAM)
        else {
            return String::new(); // the language was checked in `load`
        };
        let phrases: Vec<&str> = phrases.iter().map(String::as_str).collect();
        decoding.set_context_phrases(&phrases, PHRASE_SCORE);
        decoding.push(&PADDING);
        decoding.push(samples);
        decoding.push(&PADDING);
        decoding.finish();
        let mut text = String::new();
        for word in decoding.flatten() {
            if !word.join && !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_model_is_an_error() {
        let dir = std::env::temp_dir().join(format!("gob-voice-recognizer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = Model::load(&dir, "en").err().expect("no model file");
        assert!(missing.to_string().contains(MODEL_FILE), "{missing}");
        std::fs::write(dir.join(MODEL_FILE), "not a model").unwrap();
        assert!(matches!(Model::load(&dir, "en"), Err(Error::Model(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
