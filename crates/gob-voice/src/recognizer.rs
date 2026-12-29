//! Offline speech recognition with tinyasr (`vendor/tinyasr`, pure Rust, built in). Push to talk:
//! [`Model::recognize`] decodes a whole utterance once, leaning towards the phrases it is given, and
//! returns the text. Which phrase that text means is up to the caller (`matcher`).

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

    /// The language it was loaded for.
    pub fn language(&self) -> &str {
        &self.language
    }

    /// What was said in `audio` (16 kHz mono), leaning towards `phrases`; empty when there was no
    /// speech in it.
    pub fn recognize(&self, audio: &[i16], phrases: &[String]) -> String {
        let samples: Vec<f32> = audio.iter().map(|&s| f32::from(s) / 32768.0).collect();
        let phrases: Vec<String> = phrases.iter().flat_map(|p| spellings(p)).collect();
        if phrases.len() <= MAX_PHRASES {
            return self.decode(&samples, &phrases);
        }
        // More phrases than fit: what it sounds like without any picks those that matter.
        let heard = self.decode(&samples, &[]);
        if matcher::normalize(&heard, &self.language).is_empty() {
            return String::new(); // no speech: leaning would turn a noise into some phrase
        }
        let closest = matcher::closest(&heard, &phrases, MAX_PHRASES, &self.language);
        self.decode(&samples, &closest)
    }

    fn decode(&self, samples: &[f32], phrases: &[String]) -> String {
        let Ok(mut decoding) = tinyasr::Transcription::new(&self.models, &self.language, BEAM)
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

/// How the recognizer may write `phrase`: tinyasr leans only towards text it could write itself, so
/// punctuation goes; a word with a hyphen inside counts as written with it and as two words.
fn spellings(phrase: &str) -> Vec<String> {
    let clean = |keep: &[char]| -> String {
        let words: Vec<&str> = phrase
            .split(|c: char| !c.is_alphanumeric() && !keep.contains(&c))
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|w| !w.is_empty())
            .collect();
        words.join(" ").replace('\u{2019}', "'")
    };
    let mut found = vec![clean(&['\'', '\u{2019}'])];
    let hyphens = clean(&['\'', '\u{2019}', '-']);
    if hyphens != found[0] {
        found.push(hyphens);
    }
    found.retain(|p| !p.is_empty());
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_are_spelled_as_they_are_written_down() {
        assert_eq!(spellings("Gear down!"), ["Gear down"]);
        assert_eq!(
            spellings("auto-pilot, on"),
            ["auto pilot on", "auto-pilot on"]
        );
        assert_eq!(spellings("l\u{2019}avion - 'go'"), ["l'avion go"]);
        assert!(spellings("...").is_empty());
    }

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
