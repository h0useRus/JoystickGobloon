//! Voice commands: microphone capture (`audio`), offline speech recognition (`recognizer`: tinyasr
//! writes down what was said, leaning towards the profile's phrases, and `matcher` finds the phrase
//! it means), the speech models downloaded on demand (`models`) and Piper voices for text to
//! speech (`tts`).

pub mod audio;
pub mod download;
pub mod matcher;
pub mod models;
mod platform;
pub mod recognizer;
mod service;
pub mod tts;

pub use audio::{Capture, MAX_GAIN, Microphone, SAMPLE_RATE, microphones};
pub use matcher::Heard;
pub use models::ModelInfo;
pub use service::{VoiceConfig, VoiceEvent, VoiceService};

/// Why voice input is not available.
#[derive(Debug)]
pub enum Error {
    /// The voice library (sherpa-onnx, for text to speech) was not found, is another version or
    /// is missing a function.
    Library(String),
    /// The speech model folder could not be loaded.
    Model(String),
    /// The microphone could not be opened.
    Audio(String),
    /// A speech model could not be downloaded or unpacked.
    Download(String),
    /// The download was cancelled.
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Library(e) => write!(f, "speech library: {e}"),
            Self::Model(e) => write!(f, "speech model: {e}"),
            Self::Audio(e) => write!(f, "microphone: {e}"),
            Self::Download(e) => write!(f, "speech model download: {e}"),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for Error {}
