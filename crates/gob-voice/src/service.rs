//! [`VoiceService`]: voice commands on a thread of their own (below normal priority). It loads the
//! speech model, opens a microphone while it is told to listen (or keeps the profile's microphones
//! open, see [`VoiceConfig::keep_open`]) and collects each utterance until shortly after listening
//! stops ([`POST_ROLL`]). A second thread decodes and reports them in turn, so audio and button
//! presses are never kept waiting by it. Nothing on the caller's thread waits for audio or the
//! model. The model is in memory only around commands: it loads again at the press, while the user
//! speaks, and goes after a quiet while ([`MODEL_IDLE`]). A kept-open microphone that stops
//! working (a headset reconnecting) is opened again as soon as it is back.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::matcher::{self, Heard};
use crate::recognizer::Model;
use crate::{Capture, Error};

/// How often the thread looks for commands while audio comes in.
const POLL: Duration = Duration::from_millis(10);

/// How often open microphones are checked, and missing kept-open ones retried.
const CHECK: Duration = Duration::from_millis(500);

/// How often a microphone opened in place of a missing chosen one looks for the chosen one.
const LOOK_FOR_CHOSEN: Duration = Duration::from_secs(2);

/// The longest wait between two tries to open a microphone that fails or keeps stopping: each
/// failure doubles the wait from [`CHECK`] up to this.
const MAX_RETRY: Duration = Duration::from_secs(30);

/// A microphone that has worked this long is fine again: its next stop is retried at once.
const STABLE: Duration = Duration::from_secs(30);

/// Less audio than this (16 kHz samples, 0.15 s) is a slip of the button, not an utterance.
const MIN_SAMPLES: usize = 2_400;

/// The most audio one utterance keeps (30 s): a button held down by mistake must not fill the
/// memory or keep the voice thread busy decoding minutes of audio; a command is said well within.
const MAX_SAMPLES: usize = 30 * 16_000;

/// Audio kept from before listening starts on an open microphone (0.3 s), so a word started
/// just before the press is heard whole.
const PRE_ROLL: usize = 4_800;

/// How long an utterance goes on after listening stops: the button is often let go before the
/// last word is over.
const POST_ROLL: Duration = Duration::from_millis(300);

/// How long the listener gets to answer a command that was heard with other phrases (it opened or
/// closed a group) before the next utterance is decoded.
const SETTLE: Duration = Duration::from_millis(60);

/// The speech model not needed this long is unloaded (it takes about 50 MB); the next press loads
/// it again, in a fraction of a second.
const MODEL_IDLE: Duration = Duration::from_secs(60);

/// What the service needs to run.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceConfig {
    /// The speech model's folder.
    pub model: PathBuf,
    /// The language spoken (`en`, `de`...), one of the model's.
    pub language: String,
    /// Microphone gain (see [`Capture::set_gain`]).
    pub gain: f32,
    /// Utterances heard with a lower confidence (0.0..=1.0) count as not recognized.
    pub min_confidence: f32,
    /// Keep the microphones of [`VoiceService::set_microphones`] open between utterances: some
    /// give silence for a second or two after they open, which would swallow short commands.
    /// Only audio while listening is recognized.
    pub keep_open: bool,
}

/// What the service reports.
#[derive(Debug, Clone, PartialEq)]
pub enum VoiceEvent {
    /// The model is loaded: listening works from now on.
    Ready,
    /// The service cannot listen: no model (it ignores requests from now on), or the model could
    /// not be loaded again for a press (the next press tries, [`VoiceEvent::Ready`] says it works).
    Failed(String),
    /// Listening on a microphone started (`true`) or stopped.
    Listening { microphone: String, on: bool },
    /// An utterance ended. `command` is the id of the command whose phrase was heard, `None`
    /// when it was none of them or too unsure.
    Heard {
        command: Option<u32>,
        text: String,
        confidence: f32,
    },
}

/// Turns an utterance's audio into an index into the phrases: the recognizer and the matcher, or a
/// fake in tests.
trait Recognize: Send {
    /// Gets ready to hear (loads the model); nothing when it is.
    fn load(&mut self) -> Result<(), Error>;
    /// Lets go of what [`Recognize::load`] took.
    fn unload(&mut self);
    /// Nothing is heard while not loaded.
    fn hear(&mut self, audio: &[i16], phrases: &Phrases) -> Heard;
}

/// The speech model, while it is loaded.
struct Speech {
    folder: PathBuf,
    language: String,
    model: Option<Model>,
}

impl Recognize for Speech {
    fn load(&mut self) -> Result<(), Error> {
        if self.model.is_none() {
            let started = Instant::now();
            self.model = Some(Model::load(&self.folder, &self.language)?);
            log::debug!(
                "voice: speech model {} loaded in {:?}",
                self.folder.display(),
                started.elapsed()
            );
        }
        Ok(())
    }

    fn unload(&mut self) {
        if self.model.take().is_some() {
            log::debug!("voice: speech model unloaded after a quiet while");
        }
    }

    fn hear(&mut self, audio: &[i16], phrases: &Phrases) -> Heard {
        let texts: Vec<String> = phrases.iter().map(|(_, p)| p.clone()).collect();
        let text = self
            .model
            .as_ref()
            .map(|m| m.recognize(audio, &texts))
            .unwrap_or_default();
        matcher::hear(&text, phrases, &self.language)
    }
}

/// How an open microphone is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Health {
    Working,
    /// It stopped working: close it and open it again.
    Lost,
    /// It works, but stands in for the chosen microphone, which is connected now: switch once
    /// that one opens.
    Better,
}

/// An open microphone, as the worker sees it.
trait Mic: Send {
    fn health(&mut self) -> Health;
}

/// A [`Capture`], possibly standing in for a chosen microphone that was not connected.
struct Opened {
    capture: Capture,
    /// The chosen microphone this one stands in for.
    stand_in_for: Option<String>,
    looked: Instant,
}

impl Mic for Opened {
    fn health(&mut self) -> Health {
        if self.capture.lost() {
            return Health::Lost;
        }
        match &self.stand_in_for {
            Some(chosen) if self.looked.elapsed() >= LOOK_FOR_CHOSEN => {
                self.looked = Instant::now();
                if crate::microphones().iter().any(|m| &m.id == chosen) {
                    Health::Better
                } else {
                    Health::Working
                }
            }
            _ => Health::Working,
        }
    }
}

/// What the voice thread sets up: decoding and microphones.
type Setup = (Box<dyn Recognize>, OpenMicrophone);
/// Opens a microphone with a gain; it sends its samples to the sink until the result is dropped.
type OpenMicrophone =
    Box<dyn FnMut(&str, f32, Box<dyn FnMut(&[i16]) + Send>) -> Result<Box<dyn Mic>, Error> + Send>;

enum Request {
    Listen { microphone: String, on: bool },
    Phrases(Vec<(u32, String)>),
    Gain(f32),
    Microphones(Vec<String>),
}

/// The commands and their phrases: (command id, phrase).
type Phrases = Arc<Vec<(u32, String)>>;

/// The voice thread. Dropping it closes every microphone and ends the thread.
pub struct VoiceService {
    requests: Option<Sender<Request>>,
    thread: Option<JoinHandle<()>>,
    /// The model is loaded (or failed to): the thread then ends quickly.
    set_up: Arc<AtomicBool>,
    /// The service was dropped: nothing more is decoded or reported as heard.
    quit: Arc<AtomicBool>,
}

impl VoiceService {
    /// Starts the thread, which loads the model (reported as [`VoiceEvent::Ready`] or [`VoiceEvent::Failed`]) and then listens for `phrases`: (command id, phrase).
    pub fn start(
        config: VoiceConfig,
        phrases: Vec<(u32, String)>,
        events: Sender<VoiceEvent>,
    ) -> Self {
        let settings = Settings {
            gain: config.gain,
            min_confidence: config.min_confidence,
            keep_open: config.keep_open,
        };
        let setup = move || -> Result<Setup, Error> {
            // Loaded now to say at once when it cannot be.
            let mut speech = Speech {
                folder: config.model,
                language: config.language,
                model: None,
            };
            speech.load()?;
            log::info!("voice: speech model {} works", speech.folder.display());
            // Chosen microphones already reported missing: said once, not on every reopen.
            let mut reported = HashSet::new();
            let open: OpenMicrophone = Box::new(move |microphone, gain, sink| {
                // A chosen microphone that is not connected: the default one instead.
                let known = microphone.is_empty()
                    || crate::microphones().iter().any(|m| m.id == microphone);
                if known {
                    reported.remove(microphone);
                } else if reported.insert(microphone.to_string()) {
                    log::warn!("voice: microphone {microphone:?} not found, using the default one");
                }
                let id = (known && !microphone.is_empty()).then_some(microphone);
                Ok(Box::new(Opened {
                    capture: Capture::open(id, gain, sink)?,
                    stand_in_for: (!known).then(|| microphone.to_string()),
                    looked: Instant::now(),
                }) as Box<dyn Mic>)
            });
            Ok((Box::new(speech), open))
        };
        Self::spawn(setup, settings, MODEL_IDLE, phrases, events)
    }

    fn spawn(
        setup: impl FnOnce() -> Result<Setup, Error> + Send + 'static,
        settings: Settings,
        idle: Duration,
        phrases: Vec<(u32, String)>,
        events: Sender<VoiceEvent>,
    ) -> Self {
        let (requests, inbox) = mpsc::channel();
        let set_up = Arc::new(AtomicBool::new(false));
        let done = set_up.clone();
        let quit = Arc::new(AtomicBool::new(false));
        let quitting = quit.clone();
        let thread = std::thread::Builder::new()
            .name("gob-voice".into())
            .spawn(move || {
                crate::platform::lower_priority();
                match setup() {
                    Ok((speech, open)) => {
                        done.store(true, Ordering::Release);
                        let phrases = Arc::new(phrases);
                        let latest = Arc::new(Mutex::new(phrases.clone()));
                        let pending = Arc::new(AtomicUsize::new(0));
                        let speaking = Arc::new(());
                        let (jobs, queue) = mpsc::channel();
                        let decoder = Decoder {
                            speech,
                            idle,
                            speaking: speaking.clone(),
                            failed: false,
                            min_confidence: settings.min_confidence,
                            events: events.clone(),
                            latest: latest.clone(),
                            pending: pending.clone(),
                            quit: quitting,
                        };
                        // Ends by itself once the worker has gone; nobody waits for it.
                        let spawned = std::thread::Builder::new()
                            .name("gob-voice-decode".into())
                            .spawn(move || {
                                crate::platform::lower_priority();
                                decoder.run(&queue);
                            });
                        if let Err(e) = spawned {
                            log::error!("voice commands off: {e}");
                            let _ = events.send(VoiceEvent::Failed(e.to_string()));
                            return;
                        }
                        let worker = Worker {
                            jobs,
                            speaking,
                            pending,
                            latest,
                            open,
                            settings,
                            phrases,
                            events,
                            mics: HashMap::new(),
                            warm: Vec::new(),
                            retry: HashMap::new(),
                            checked: Instant::now(),
                        };
                        let _ = worker.events.send(VoiceEvent::Ready);
                        worker.run(&inbox);
                    }
                    Err(e) => {
                        done.store(true, Ordering::Release);
                        log::error!("voice commands off: {e}");
                        let _ = events.send(VoiceEvent::Failed(e.to_string()));
                    }
                }
            })
            .ok();
        Self {
            requests: Some(requests),
            thread,
            set_up,
            quit,
        }
    }

    /// Starts (`on`) or stops listening on a microphone (its id; empty = the default one).
    /// Stopping ends the utterance after [`POST_ROLL`]: what was heard comes as
    /// [`VoiceEvent::Heard`].
    pub fn listen(&self, microphone: &str, on: bool) {
        self.send(Request::Listen {
            microphone: microphone.to_string(),
            on,
        });
    }

    /// Listens for these phrases from the next utterance on. One under way keeps its own, unless
    /// it began before the last one was reported: then it could not know better and takes these.
    pub fn set_phrases(&self, phrases: Vec<(u32, String)>) {
        self.send(Request::Phrases(phrases));
    }

    /// The gain of microphones opened from now on.
    pub fn set_gain(&self, gain: f32) {
        self.send(Request::Gain(gain));
    }

    /// The microphones the profile listens on: with [`VoiceConfig::keep_open`] they open now and
    /// stay open, the others close.
    pub fn set_microphones(&self, microphones: Vec<String>) {
        self.send(Request::Microphones(microphones));
    }

    fn send(&self, request: Request) {
        if let Some(r) = &self.requests {
            let _ = r.send(request);
        }
    }
}

impl Drop for VoiceService {
    /// Waits for the thread to close the microphones, unless it is still loading the model
    /// (seconds on a slow disk): then it is left to end by itself once loaded. An utterance not
    /// decoded yet is dropped; one being decoded is not waited for and not reported.
    fn drop(&mut self) {
        self.quit.store(true, Ordering::Release);
        self.requests = None;
        if let Some(t) = self.thread.take()
            && self.set_up.load(Ordering::Acquire)
        {
            let _ = t.join();
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Settings {
    gain: f32,
    min_confidence: f32,
    keep_open: bool,
}

/// An utterance being heard, then waiting to be decoded.
struct Utterance {
    audio: Vec<i16>,
    /// The phrases it is decoded with.
    phrases: Phrases,
    /// It began before the one before it was reported: `phrases` may be out of date by the time
    /// it is decoded, and the latest are taken instead.
    follows: bool,
    /// Samples taken in since listening started (the pre-roll not counted).
    samples: usize,
    /// Loudest of them.
    peak: u16,
    /// Listening stopped: when the utterance ends.
    ends: Option<Instant>,
    /// While it lives the decoder keeps the model ([`Decoder::speaking`]).
    _speaking: Arc<()>,
}

/// An open microphone.
struct OpenMic {
    device: Box<dyn Mic>,
    opened: Instant,
    audio: Receiver<Vec<i16>>,
    /// The last [`PRE_ROLL`] samples while nobody listens.
    recent: VecDeque<i16>,
    utterance: Option<Utterance>,
}

impl OpenMic {
    /// Takes the audio that came in: to the utterance, else into `recent`.
    fn take_audio(&mut self) {
        while let Ok(s) = self.audio.try_recv() {
            match &mut self.utterance {
                Some(u) => {
                    let room = MAX_SAMPLES.saturating_sub(u.samples);
                    if room == 0 {
                        continue;
                    }
                    let s = &s[..s.len().min(room)];
                    u.samples += s.len();
                    let peak = s.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
                    u.peak = u.peak.max(peak);
                    u.audio.extend_from_slice(s);
                }
                None => {
                    self.recent.extend(&s);
                    let extra = self.recent.len().saturating_sub(PRE_ROLL);
                    self.recent.drain(..extra);
                }
            }
        }
    }
}

/// What the decoder is asked to do.
enum Job {
    /// Somebody starts to speak: the model will be needed.
    Load,
    Decode(Utterance),
}

/// Decodes utterances one after the other, on a thread of its own.
struct Decoder {
    speech: Box<dyn Recognize>,
    /// How long the model stays loaded with nothing to do.
    idle: Duration,
    /// Shared with every utterance: more than this one = somebody speaks, however long, and the
    /// model stays loaded.
    speaking: Arc<()>,
    /// The model did not load the last time (reported once).
    failed: bool,
    min_confidence: f32,
    events: Sender<VoiceEvent>,
    latest: Arc<Mutex<Phrases>>,
    pending: Arc<AtomicUsize>,
    quit: Arc<AtomicBool>,
}

impl Decoder {
    fn run(mut self, queue: &Receiver<Job>) {
        loop {
            let job = match queue.recv_timeout(self.idle) {
                Ok(job) => job,
                // The worker holds one too.
                Err(RecvTimeoutError::Timeout) if Arc::strong_count(&self.speaking) > 2 => {
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.speech.unload();
                    // Nothing to unload any more: sleep until there is something to do.
                    match queue.recv() {
                        Ok(job) => job,
                        Err(_) => return,
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if self.quit.load(Ordering::Acquire) {
                return;
            }
            self.load();
            if let Job::Decode(utterance) = job {
                self.report(utterance);
                self.pending.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }

    /// Loads the model unless it is loaded; says when it stops or starts to work.
    fn load(&mut self) {
        match self.speech.load() {
            Ok(()) if self.failed => {
                self.failed = false;
                let _ = self.events.send(VoiceEvent::Ready);
            }
            Ok(()) => {}
            Err(e) if !self.failed => {
                self.failed = true;
                log::error!("voice commands do not work: {e}");
                let _ = self.events.send(VoiceEvent::Failed(e.to_string()));
            }
            Err(_) => {}
        }
    }

    /// Reports what was said in `u`.
    fn report(&mut self, u: Utterance) {
        let phrases = if u.follows {
            self.latest
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        } else {
            u.phrases
        };
        let heard = self.speech.hear(&u.audio, &phrases);
        if self.quit.load(Ordering::Acquire) {
            return;
        }
        let command = heard
            .phrase
            .filter(|_| heard.confidence >= self.min_confidence)
            .and_then(|i| phrases.get(i))
            .map(|(id, _)| *id);
        log::debug!(
            "voice: {:.1} s, loudest {:.2}: heard {:?} ({:.2}) -> {}",
            u.samples as f32 / crate::SAMPLE_RATE as f32,
            f32::from(u.peak) / f32::from(i16::MAX),
            heard.text,
            heard.confidence,
            command.map_or("nothing".to_string(), |c| format!("command {c}"))
        );
        let _ = self.events.send(VoiceEvent::Heard {
            command,
            text: heard.text,
            confidence: heard.confidence,
        });
        if command.is_some() {
            std::thread::sleep(SETTLE);
        }
    }
}

struct Worker {
    jobs: Sender<Job>,
    /// Given to every utterance ([`Decoder::speaking`]).
    speaking: Arc<()>,
    /// How many utterances are not reported yet.
    pending: Arc<AtomicUsize>,
    /// `phrases`, for the decoder.
    latest: Arc<Mutex<Phrases>>,
    open: OpenMicrophone,
    settings: Settings,
    phrases: Phrases,
    events: Sender<VoiceEvent>,
    mics: HashMap<String, OpenMic>,
    /// Microphones kept open ([`VoiceConfig::keep_open`]).
    warm: Vec<String>,
    /// Microphones that failed to open or stopped lately, and when to try them again.
    retry: HashMap<String, Retry>,
    checked: Instant,
}

/// When to try a microphone again.
struct Retry {
    at: Instant,
    /// The wait before `at`, doubled on each failure.
    delay: Duration,
    /// Its failure to open is in the log: said again only once it opens.
    warned: bool,
}

impl Retry {
    fn due(&self) -> bool {
        Instant::now() >= self.at
    }

    fn back_off(&mut self) {
        self.delay = (self.delay * 2).clamp(CHECK, MAX_RETRY);
        self.at = Instant::now() + self.delay;
    }
}

impl Worker {
    fn run(mut self, inbox: &Receiver<Request>) {
        loop {
            // Nothing open: sleep until a request (or the next retry of a kept-open microphone);
            // else also take the audio every POLL.
            let request = if !self.mics.is_empty() {
                inbox.recv_timeout(POLL)
            } else if !self.warm.is_empty() {
                inbox.recv_timeout(CHECK)
            } else {
                inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match request {
                Ok(r) => self.handle(r),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            for mic in self.mics.values_mut() {
                mic.take_audio();
            }
            self.finish_ended(Instant::now());
            if self.checked.elapsed() >= CHECK {
                self.checked = Instant::now();
                self.check();
            }
        }
        // Nobody waits for what is being said any more: it is dropped, not decoded.
        for (microphone, open) in self.mics.drain() {
            if open.utterance.is_some() {
                let _ = self.events.send(VoiceEvent::Listening {
                    microphone,
                    on: false,
                });
            }
        }
    }

    fn handle(&mut self, request: Request) {
        match request {
            Request::Listen {
                microphone,
                on: true,
            } => self.start(microphone),
            Request::Listen {
                microphone,
                on: false,
            } => self.stop(&microphone),
            Request::Phrases(phrases) => {
                self.phrases = Arc::new(phrases);
                *self.latest.lock().unwrap_or_else(|e| e.into_inner()) = self.phrases.clone();
            }
            Request::Gain(gain) => self.settings.gain = gain,
            Request::Microphones(microphones) => {
                self.warm = if self.settings.keep_open {
                    microphones
                } else {
                    Vec::new()
                };
                self.retry.clear();
                for m in self.warm.clone() {
                    self.open_warm(&m);
                }
                let idle: Vec<String> = self
                    .mics
                    .iter()
                    .filter(|(m, open)| open.utterance.is_none() && !self.warm.contains(m))
                    .map(|(m, _)| m.clone())
                    .collect();
                for m in idle {
                    self.mics.remove(&m);
                }
            }
        }
    }

    /// Closes microphones that stopped working, switches stand-ins to the chosen microphone and
    /// opens the kept-open ones again, each failure waiting longer for the next try. One that is
    /// in an utterance waits for it to end.
    fn check(&mut self) {
        let mut lost = Vec::new();
        let mut better = Vec::new();
        for (m, open) in &mut self.mics {
            if open.utterance.is_some() {
                continue;
            }
            match open.device.health() {
                Health::Working => {
                    // Fine for a while: a later stop is retried at once again.
                    if open.opened.elapsed() >= STABLE
                        && self.retry.get(m).is_some_and(|r| !r.warned)
                    {
                        self.retry.remove(m);
                    }
                }
                Health::Lost => lost.push(m.clone()),
                Health::Better => better.push(m.clone()),
            }
        }
        for m in lost {
            self.mics.remove(&m);
            match self.retry.get_mut(&m) {
                None => {
                    log::info!("voice: microphone {m:?} stopped, opening it again");
                    let retry = Retry {
                        at: Instant::now(),
                        delay: Duration::ZERO,
                        warned: false,
                    };
                    self.retry.insert(m, retry);
                }
                // Stopped again soon after opening: give it longer.
                Some(r) => {
                    r.back_off();
                    log::debug!(
                        "voice: microphone {m:?} stopped again, next try in {:?}",
                        r.delay
                    );
                }
            }
        }
        for m in better {
            if self.retry.get(&m).is_some_and(|r| !r.due()) {
                continue;
            }
            // The stand-in stays until the chosen microphone really opens.
            match self.open(&m) {
                Ok(open) => {
                    log::info!("voice: microphone {m:?} is connected again");
                    self.mics.insert(m.clone(), open);
                    self.opened(&m);
                }
                Err(e) => self.failed(&m, &e),
            }
        }
        for m in self.warm.clone() {
            self.open_warm(&m);
        }
    }

    /// Opens a kept-open microphone unless it is open or waits for its next try.
    fn open_warm(&mut self, microphone: &str) {
        if self.mics.contains_key(microphone)
            || self.retry.get(microphone).is_some_and(|r| !r.due())
        {
            return;
        }
        if let Err(e) = self.open_mic(microphone) {
            self.failed(microphone, &e);
        }
    }

    /// A microphone did not open: logged once until it opens, tried again later.
    fn failed(&mut self, microphone: &str, e: &Error) {
        let r = self
            .retry
            .entry(microphone.to_string())
            .or_insert_with(|| Retry {
                at: Instant::now(),
                delay: Duration::ZERO,
                warned: false,
            });
        r.back_off();
        if r.warned {
            log::debug!("voice: {e}; next try in {:?}", r.delay);
        } else {
            r.warned = true;
            log::warn!("voice: {e}");
        }
    }

    /// A microphone opened: if its failure was logged, so is its return.
    fn opened(&mut self, microphone: &str) {
        if let Some(r) = self.retry.get_mut(microphone)
            && r.warned
        {
            r.warned = false;
            log::info!("voice: microphone {microphone:?} is back");
        }
    }

    /// Opens a microphone unless it is open.
    fn open_mic(&mut self, microphone: &str) -> Result<(), Error> {
        if self.mics.contains_key(microphone) {
            return Ok(());
        }
        let open = self.open(microphone)?;
        self.mics.insert(microphone.to_string(), open);
        self.opened(microphone);
        Ok(())
    }

    fn open(&mut self, microphone: &str) -> Result<OpenMic, Error> {
        let (tx, audio) = mpsc::channel();
        let sink = Box::new(move |s: &[i16]| {
            let _ = tx.send(s.to_vec());
        });
        let device = (self.open)(microphone, self.settings.gain, sink)?;
        Ok(OpenMic {
            device,
            opened: Instant::now(),
            audio,
            recent: VecDeque::new(),
            utterance: None,
        })
    }

    fn start(&mut self, microphone: String) {
        // Pressed again right after letting go: a new utterance, on the microphone as it is open.
        if self.ends(&microphone).is_some() {
            self.end_utterance(&microphone);
        }
        if self
            .mics
            .get(&microphone)
            .is_some_and(|m| m.utterance.is_some())
        {
            return;
        }
        if let Err(e) = self.open_mic(&microphone) {
            log::error!("voice: {e}");
            return;
        }
        let _ = self.jobs.send(Job::Load);
        let mic = self.mics.get_mut(&microphone).expect("just opened");
        mic.take_audio();
        mic.utterance = Some(Utterance {
            audio: mic.recent.drain(..).collect(),
            phrases: self.phrases.clone(),
            follows: self.pending.load(Ordering::Acquire) > 0,
            samples: 0,
            peak: 0,
            ends: None,
            _speaking: self.speaking.clone(),
        });
        let _ = self.events.send(VoiceEvent::Listening {
            microphone,
            on: true,
        });
    }

    /// When the utterance on `microphone` ends, if listening stopped.
    fn ends(&self, microphone: &str) -> Option<Instant> {
        self.mics.get(microphone)?.utterance.as_ref()?.ends
    }

    /// Listening stopped: the utterance ends after [`POST_ROLL`], a slip of the button at once.
    fn stop(&mut self, microphone: &str) {
        let Some(mic) = self.mics.get_mut(microphone) else {
            return;
        };
        mic.take_audio();
        let Some(u) = &mut mic.utterance else {
            return;
        };
        if u.samples < MIN_SAMPLES {
            self.finish(microphone);
        } else if u.ends.is_none() {
            u.ends = Some(Instant::now() + POST_ROLL);
        }
    }

    /// Ends the utterances whose time has come.
    fn finish_ended(&mut self, now: Instant) {
        let ended: Vec<String> = self
            .mics
            .keys()
            .filter(|m| self.ends(m).is_some_and(|at| at <= now))
            .cloned()
            .collect();
        for microphone in ended {
            self.finish(&microphone);
        }
    }

    /// Ends the utterance and closes the microphone unless it is kept open.
    fn finish(&mut self, microphone: &str) {
        self.end_utterance(microphone);
        if !self.warm.iter().any(|m| m == microphone) {
            self.mics.remove(microphone);
        }
    }

    /// Ends the utterance and hands it to the decoder, which reports what was heard.
    fn end_utterance(&mut self, microphone: &str) {
        let Some(mic) = self.mics.get_mut(microphone) else {
            return;
        };
        mic.take_audio();
        let Some(u) = mic.utterance.take() else {
            return;
        };
        let _ = self.events.send(VoiceEvent::Listening {
            microphone: microphone.to_string(),
            on: false,
        });
        if u.samples < MIN_SAMPLES {
            return;
        }
        if u.peak == 0 {
            log::warn!(
                "voice: microphone {:?} gave only silence: muted, its level at 0, blocked by the \
                 system's privacy settings, or silent for a while after it opens",
                microphone
            );
        }
        self.pending.fetch_add(1, Ordering::AcqRel);
        let _ = self.jobs.send(Job::Decode(u));
    }
}

#[cfg(test)]
mod tests;
