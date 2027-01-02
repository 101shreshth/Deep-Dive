// not Bend: upstream BUADive voice capture and its tests are written in Rust.
#[cfg(all(test, windows, target_arch = "x86_64"))]
mod replay;

use crate::corrector::ContextSpeechCorrector;
use crate::ffi::TranscribeEngine;
use crate::resampler::Resampler16k;
use crate::ring::AudioRingBuffer;
use crate::silero::VadEngine;
use crate::speaker::{SpeakerProfile, SpeakerVerifier};
use crate::speech_out::SpeechFeedbackGuard;
use crate::steerer::{classify_speech_signal, IncrementalWordSteerer, SteerDecision};
use anyhow::{anyhow, Result};
use buadive_core::{SteerEvent, SteerSignal, SteeringHub, VoiceConfig};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::{Mutex, RwLock};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub struct VoiceUiState {
    pub ready: bool,
    pub listening: bool,
    pub monitoring: bool,
    /// Muted by the user. Nothing but the user opens the microphone again.
    pub muted: bool,
    pub enrollment_started: Option<Instant>,
    pub enrollment_result: Option<String>,
    /// True when the local STT model was automatically unloaded after inactivity to free RAM.
    /// Pressing the mic shortcut reloads it seamlessly on demand.
    pub unloaded_idle: bool,
    /// True during the brief ~500ms window while an unloaded STT model is reloading into RAM.
    pub reloading: bool,
    pub mic_name: String,
    pub backend_label: String,
    pub partial_transcript: String,
    pub last_heard: String,
    /// When "Filter other voices" last ignored someone, and the words. Empty words came from standby,
    /// which shows none. Newer speech clears it.
    pub filtered: Option<(Instant, String)>,
    /// When something an open microphone heard was last taken as not meant for Deep Dive, and the words.
    pub aside: Option<(Instant, String)>,
    /// Only actual VAD frames refresh the indicator, never background RMS.
    pub last_voice_frame: Option<Instant>,
    pub rms_level: f32,
    pub waveform: [f32; 16],
    pub last_error: Option<String>,
    /// Counts finished model loads, so a UI that polls sees a reload even when it ended as before.
    pub revision: u64,
}

enum VoiceCmd {
    Reload(VoiceConfig),
    MonitorFeedback,
    StartListening,
    StopListening,
    /// The shortcut that opened the microphone for this turn was released.
    FinishListening(u64),
    SetDevice(Option<String>),
    AcceptEveryone,
    Shutdown,
}

/// Names every microphone (deduplicated, with the system default listed first).
#[cfg(not(target_os = "macos"))]
pub fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|d| d.name().ok());
    let mut names = Vec::new();
    if let Some(ref def) = default_name {
        names.push(def.clone());
    }
    if let Ok(devs) = host.input_devices() {
        for d in devs {
            if let Ok(name) = d.name() {
                if !name.trim().is_empty() && !names.iter().any(|existing| existing == &name) {
                    names.push(name);
                }
            }
        }
    }
    names
}

/// Names every microphone (deduplicated, with the system default listed first).
/// Safe on the main thread: cpal opens each microphone to list it, which makes macOS ask for
/// access and blocks the caller until the user answers. This only reads device properties.
#[cfg(target_os = "macos")]
pub fn list_input_devices() -> Vec<String> {
    use coreaudio::audio_unit::macos_helpers::{get_audio_device_ids, get_default_device_id, get_device_name};
    let mut names = Vec::new();
    let devices = get_audio_device_ids().unwrap_or_default();
    for id in get_default_device_id(true).into_iter().chain(devices) {
        if !crate::echo::has_input(id) {
            continue;
        }
        if let Ok(name) = get_device_name(id) {
            if !name.trim().is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

fn select_input_device(preferred: Option<&str>) -> Result<cpal::Device> {
    let host = cpal::default_host();
    if let Some(target) = preferred.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(devs) = host.input_devices() {
            for d in devs {
                if d.name().ok().as_deref() == Some(target) {
                    return Ok(d);
                }
            }
        }
        tracing::warn!(
            "Preferred microphone {:?} not found; falling back to system default",
            target
        );
    }
    host.default_input_device()
        .ok_or_else(|| anyhow!("no default microphone found"))
}

/// Manages true always-listening local WASAPI microphone capture, anti-aliased 16 kHz resampling,
/// Moonshine Medium / local streaming STT (`transcribe.dll`), pre-speech buffered VAD,
/// and live ~3-word mid-flight steering into `SteeringHub`.
#[derive(Clone)]
pub struct VoiceEngine {
    tx: mpsc::Sender<VoiceCmd>,
    ui_state: Arc<RwLock<VoiceUiState>>,
    listening_flag: Arc<AtomicBool>,
    mute: MuteState,
    hub: SteeringHub,
    confirm_intercept: Arc<AtomicBool>,
    confirm_transcript: Arc<RwLock<String>>,
    corrector: ContextSpeechCorrector,
    speech_guard: SpeechFeedbackGuard,
}

/// What the capture thread and the mute button share.
#[derive(Clone, Default)]
struct MuteState {
    /// A closed microphone is muted, unless the wake word is on and waiting in standby.
    muted: Arc<AtomicBool>,
    wake_word: Arc<AtomicBool>,
    /// Muted again as soon as the held shortcut is released.
    held: Arc<AtomicBool>,
    /// The sentence being spoken, or 0. Whoever takes it decides its fate: the capture thread
    /// finishes it, or mute withdraws it. It can never be both sent and withdrawn.
    speaking: Arc<AtomicU64>,
    /// Changes together with the listening flag, so a late key release can't close a newer press.
    opening: Arc<Mutex<Opening>>,
}

/// Why the microphone is open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum OpenFor {
    /// Anything, until it is closed. Not everything it hears is meant for Deep Dive.
    #[default]
    Anything,
    /// What is said while the shortcut is held.
    Hold,
    /// The request after "Hey Dive". Then it waits for "Hey Dive" again.
    OneRequest,
}

#[derive(Default)]
struct Opening {
    turn: u64,
    why: OpenFor,
    /// The key is up, but the capture thread has not reached the end of the phrase yet.
    closing: bool,
    /// When the user or the app opened it. The first words after that are meant for Deep Dive.
    at: Option<Instant>,
}

/// How long "Hey Dive" on its own waits for the request.
const REQUEST_WAIT: Duration = Duration::from_secs(10);
/// Someone who opens the microphone and speaks this soon is talking to Deep Dive.
const JUST_OPENED: Duration = Duration::from_secs(6);
/// People start speaking as they press the shortcut. Eight frames are about a quarter of a second.
const PRESS_LEAD_FRAMES: usize = 8;

impl MuteState {
    fn new(cfg: &VoiceConfig) -> Self {
        let state = Self::default();
        state.wake_word.store(cfg.wake_on_hey_dive, Ordering::SeqCst);
        state.muted.store(!cfg.always_listening && !cfg.wake_on_hey_dive, Ordering::SeqCst);
        state
    }

    /// Turning the wake word on is a request for standby. Other settings leave mute alone.
    fn set_wake_word(&self, on: bool, listening: bool) {
        if self.wake_word.swap(on, Ordering::SeqCst) != on && !listening {
            self.muted.store(!on, Ordering::SeqCst);
        }
    }

    /// The microphone closes without the user muting it.
    fn close(&self) {
        if self.held.swap(false, Ordering::SeqCst) || !self.wake_word.load(Ordering::SeqCst) {
            self.muted.store(true, Ordering::SeqCst);
        }
    }

    fn is_muted(&self) -> bool {
        self.muted.load(Ordering::SeqCst)
    }

    fn open_for(&self, listening: &AtomicBool, why: OpenFor) {
        let mut opening = self.opening.lock();
        *opening = Opening { turn: opening.turn + 1, why, closing: false, at: Some(Instant::now()) };
        listening.store(true, Ordering::SeqCst);
    }

    /// The held phrase of this turn is over. A newer press keeps the microphone open.
    fn close_turn(&self, listening: &AtomicBool, turn: u64) {
        let opening = self.opening.lock();
        if opening.turn == turn { listening.store(false, Ordering::SeqCst); }
    }

    /// Goes back to standby if the microphone was only open for one request.
    fn end_request(&self, listening: &AtomicBool) -> bool {
        let opening = self.opening.lock();
        opening.why == OpenFor::OneRequest && listening.swap(false, Ordering::SeqCst)
    }

    /// Whether the user has just shown that they are talking to Deep Dive.
    fn is_addressed(&self) -> bool {
        let opening = self.opening.lock();
        opening.why != OpenFor::Anything || opening.at.is_some_and(|at| at.elapsed() < JUST_OPENED)
    }

    fn hears(&self, utterance: u64) -> bool {
        self.speaking.load(Ordering::SeqCst) == utterance
    }

    fn finish(&self, utterance: u64) -> bool {
        self.speaking.compare_exchange(utterance, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok()
    }

    /// Words already sent to a running task are unfinished now, so take them back.
    fn withdraw(&self, hub: &SteeringHub) {
        let speaking = self.speaking.swap(0, Ordering::SeqCst);
        if speaking != 0 {
            hub.withdraw_speech(speaking);
        }
    }
}

#[cfg(test)]
fn engine_without_a_worker(hub: SteeringHub) -> (VoiceEngine, mpsc::Receiver<VoiceCmd>) {
    let (tx, rx) = mpsc::channel();
    let engine = VoiceEngine {
        tx,
        ui_state: Arc::new(RwLock::new(VoiceUiState {
            listening: true, partial_transcript: "unfinished command".into(),
            rms_level: 0.5, waveform: [0.7; 16], ..Default::default()
        })),
        listening_flag: Arc::new(AtomicBool::new(true)),
        mute: MuteState::default(),
        hub,
        confirm_intercept: Arc::new(AtomicBool::new(false)),
        confirm_transcript: Arc::new(RwLock::new(String::new())),
        corrector: ContextSpeechCorrector::new(),
        speech_guard: SpeechFeedbackGuard::new(VoiceConfig::default().feedback_mode),
    };
    (engine, rx)
}

#[test]
fn mute_discards_speech_and_stops_the_worker_without_microphone_access() {
    let (engine, rx) = engine_without_a_worker(SteeringHub::new());
    assert!(!engine.toggle_listening());
    assert!(matches!(rx.try_recv(), Ok(VoiceCmd::StopListening)));
    assert!(!engine.is_listening());
    let state = engine.ui_state();
    assert!(!state.listening && state.muted && state.partial_transcript.is_empty());
    assert_eq!(state.waveform, [0.; 16]);
    assert!(engine.toggle_listening());
    assert!(matches!(rx.try_recv(), Ok(VoiceCmd::StartListening)));
    assert!(!engine.ui_state().muted);
}

#[test]
fn mute_withdraws_the_unfinished_sentence_and_leaves_the_task_alone() {
    let hub = SteeringHub::new();
    let (engine, _rx) = engine_without_a_worker(hub.clone());
    let mut events = hub.subscribe();
    let (epoch, generation) = (hub.cancel_epoch(), hub.intent_generation());
    let partial = SteerEvent::voice_partial("open the", "", 2).in_session(1).in_utterance(41);

    engine.mute.speaking.store(41, Ordering::SeqCst);
    hub.hold_for_speech(41);
    engine.mute();
    assert!(hub.is_withdrawn(&partial));
    assert!(!engine.mute.finish(41), "a muted sentence must not be sent afterwards");
    assert!(!hub.is_paused() && !hub.is_cancelled());
    assert_eq!((epoch, generation), (hub.cancel_epoch(), hub.intent_generation()));
    assert!(events.try_recv().is_err(), "muting is not an instruction to the agent");

    // A sentence that ended before the click was heard in full, so it stands.
    engine.unmute();
    engine.mute.speaking.store(42, Ordering::SeqCst);
    assert!(engine.mute.finish(42));
    engine.mute();
    assert!(!hub.is_withdrawn(&partial.in_utterance(42)));
}

#[test]
fn only_the_user_can_unmute() {
    let (engine, rx) = engine_without_a_worker(SteeringHub::new());
    engine.mute();
    // The confirmation card, Dive Lens and similar callers use `start_listening`.
    assert!(!engine.start_listening());
    assert!(!engine.is_listening() && engine.is_muted());
    while rx.try_recv().is_ok() {}
    engine.stop_listening();
    assert!(engine.is_muted());
    engine.unmute();
    assert!(engine.is_listening() && !engine.is_muted());

    // Without a wake word nothing else may open a microphone that Stop has closed.
    engine.stop_listening();
    assert!(engine.is_muted() && !engine.start_listening());

    // Holding the shortcut is an unmute that ends with the key.
    engine.hold_to_talk();
    assert!(engine.is_listening() && !engine.is_muted());
    engine.finish_listening();
    assert!(engine.is_muted());
}

#[test]
fn mute_and_wake_word_standby_are_different_states() {
    let (engine, _rx) = engine_without_a_worker(SteeringHub::new());
    let settings = |wake, silence| VoiceConfig { wake_on_hey_dive: wake, vad_silence_ms: silence, ..Default::default() };
    engine.stop_listening();
    engine.reload(settings(true, 700));
    assert!(!engine.is_muted(), "turning the wake word on asks for standby");
    assert!(engine.start_listening(), "a spoken confirmation may use the microphone in standby");
    engine.stop_listening();
    assert!(!engine.is_muted(), "Stop goes back to standby");
    engine.hold_to_talk();
    engine.finish_listening();
    assert!(!engine.is_muted());

    engine.unmute();
    engine.mute();
    assert!(engine.is_muted() && !engine.start_listening(), "mute also silences the wake word");
    engine.stop_listening();
    engine.reload(settings(true, 800));
    assert!(engine.is_muted(), "neither Stop nor another setting may undo mute");
    engine.hold_to_talk();
    engine.finish_listening();
    assert!(engine.is_muted(), "releasing the shortcut restores mute");

    engine.unmute();
    engine.stop_listening();
    engine.reload(settings(false, 800));
    assert!(engine.is_muted());
}

#[test]
fn the_microphone_starts_muted_unless_it_is_told_to_listen() {
    let muted = |always_listening, wake_on_hey_dive| MuteState::new(
        &VoiceConfig { always_listening, wake_on_hey_dive, ..Default::default() }).is_muted();
    assert!(muted(false, false));
    assert!(!muted(true, false) && !muted(false, true));
}

impl VoiceEngine {
    pub fn start(cfg: VoiceConfig, hub: SteeringHub) -> Self {
        let (tx, rx) = mpsc::channel::<VoiceCmd>();
        let ui_state = Arc::new(RwLock::new(VoiceUiState {
            backend_label: "Initializing local STT...".into(),
            ..Default::default()
        }));
        let listening_flag = Arc::new(AtomicBool::new(false));
        let confirm_intercept = Arc::new(AtomicBool::new(false));
        let confirm_transcript = Arc::new(RwLock::new(String::new()));
        let corrector = ContextSpeechCorrector::new();
        let speech_guard = SpeechFeedbackGuard::new(cfg.feedback_mode);
        let mute = MuteState::new(&cfg);
        let mute_bg = mute.clone();
        let hub_bg = hub.clone();

        let ui_bg = Arc::clone(&ui_state);
        let flag_bg = Arc::clone(&listening_flag);
        let confirm_flag_bg = Arc::clone(&confirm_intercept);
        let confirm_text_bg = Arc::clone(&confirm_transcript);
        let corr_bg = corrector.clone();
        let guard_bg = speech_guard.clone();
        std::thread::Builder::new()
            .name("buadive-voice-worker".into())
            .spawn(move || {
                run_voice_worker(
                    cfg,
                    hub_bg,
                    rx,
                    ui_bg,
                    flag_bg,
                    mute_bg,
                    confirm_flag_bg,
                    confirm_text_bg,
                    corr_bg,
                    guard_bg,
                );
            })
            .ok();

        Self {
            tx,
            ui_state,
            listening_flag,
            mute,
            hub,
            confirm_intercept,
            confirm_transcript,
            corrector,
            speech_guard,
        }
    }

    /// Routes live STT transcripts into the human confirmation popup without sending
    /// `"yes"` / `"no"` as a new agent task into `SteeringHub`.
    pub fn set_confirm_intercept(&self, active: bool) {
        self.confirm_transcript.write().clear();
        self.confirm_intercept.store(active, Ordering::SeqCst);
    }

    pub fn confirm_transcript(&self) -> String {
        self.confirm_transcript.read().clone()
    }

    pub fn corrector(&self) -> &ContextSpeechCorrector {
        &self.corrector
    }

    pub fn speech_guard(&self) -> &SpeechFeedbackGuard {
        &self.speech_guard
    }

    pub fn reload(&self, config: VoiceConfig) {
        self.mute.set_wake_word(config.wake_on_hey_dive, self.is_listening());
        self.ui_state.write().filtered = None;
        let _ = self.tx.send(VoiceCmd::Reload(config));
    }

    /// Turns the voice filter off at once. A reload would also load the speech model again and miss
    /// what is said meanwhile. The caller saves the setting.
    pub fn accept_everyone(&self) {
        self.ui_state.write().filtered = None;
        let _ = self.tx.send(VoiceCmd::AcceptEveryone);
    }

    /// Open the mic only for local interruption keywords while playing a reply.
    pub fn monitor_feedback(&self) {
        let _ = self.tx.send(VoiceCmd::MonitorFeedback);
    }

    /// Capture one local sample without routing it as a desktop command.
    pub fn enroll_speaker(&self) {
        let mut state = self.ui_state.write();
        if !state.ready || self.is_listening() || self.confirm_intercept.load(Ordering::SeqCst) {
            return;
        }
        state.enrollment_started = Some(Instant::now());
        state.enrollment_result = None;
        drop(state);
        self.unmute();
    }

    /// Open the microphone on the app's own initiative. Returns whether it is listening:
    /// a microphone the user muted stays off.
    pub fn start_listening(&self) -> bool {
        if self.is_muted() {
            return false;
        }
        let why = if self.is_listening() { self.mute.opening.lock().why } else { OpenFor::Anything };
        self.open(why);
        true
    }

    fn open(&self, why: OpenFor) {
        self.speech_guard.cancel_on_barge_in();
        self.ui_state.write().aside = None;
        self.mute.open_for(&self.listening_flag, why);
        let _ = self.tx.send(VoiceCmd::StartListening);
    }

    /// The user asked to be heard.
    pub fn unmute(&self) {
        self.mute.held.store(false, Ordering::SeqCst);
        self.mute.muted.store(false, Ordering::SeqCst);
        self.open(OpenFor::Anything);
    }

    /// The user is holding the shortcut. Releasing it restores mute. Returns whether the microphone
    /// was already open, so a tap can close it.
    pub fn hold_to_talk(&self) -> bool {
        let was_open = self.is_listening() && !self.mute.opening.lock().closing;
        let muted = self.is_muted() || self.mute.held.load(Ordering::SeqCst);
        self.mute.held.store(muted, Ordering::SeqCst);
        self.mute.muted.store(false, Ordering::SeqCst);
        self.open(OpenFor::Hold);
        was_open
    }

    /// The shortcut was only tapped. Keep listening until it is pressed again.
    pub fn keep_listening(&self) {
        let mut opening = self.mute.opening.lock();
        if opening.why == OpenFor::Hold { opening.why = OpenFor::Anything; }
    }

    /// Unlike cancellation, key release must pass the tail through normal
    /// transcription, speaker verification, echo and cancellation checks.
    pub fn finish_listening(&self) {
        self.mute.close();
        let turn = {
            let mut opening = self.mute.opening.lock();
            opening.closing = true;
            opening.turn
        };
        let _ = self.tx.send(VoiceCmd::FinishListening(turn));
    }

    /// Stop taking microphone input until the user unmutes: no wake word, no spoken confirmation
    /// and no restart when settings change. The current task, its queue and its replies go on.
    pub fn mute(&self) {
        self.mute.muted.store(true, Ordering::SeqCst);
        self.stop_listening();
    }

    /// Without the wake word there is no standby, so a closed microphone is a muted one.
    pub fn is_muted(&self) -> bool {
        self.mute.is_muted() || (!self.mute.wake_word.load(Ordering::SeqCst) && !self.is_listening())
    }

    /// Go back to wake-word standby if the user has it on, or mute. A muted microphone stays muted.
    pub fn stop_listening(&self) {
        self.mute.close();
        self.listening_flag.store(false, Ordering::SeqCst);
        self.mute.withdraw(&self.hub);
        let _ = self.tx.send(VoiceCmd::StopListening);
        let mut state = self.ui_state.write();
        state.listening = false;
        state.partial_transcript.clear();
        state.rms_level = 0.0;
        state.waveform.fill(0.0);
    }

    /// Preserve the current listening state when selecting an input device.
    pub fn set_input_device(&self, device_name: Option<String>) {
        let _ = self.tx.send(VoiceCmd::SetDevice(device_name));
    }

    pub fn toggle_listening(&self) -> bool {
        if self.is_listening() {
            self.mute();
            false
        } else {
            self.unmute();
            true
        }
    }

    pub fn is_listening(&self) -> bool {
        self.listening_flag.load(Ordering::SeqCst)
    }

    pub fn ui_state(&self) -> VoiceUiState {
        let mut state = self.ui_state.read().clone();
        state.muted = self.is_muted();
        if state.muted && !self.is_listening() {
            // The capture thread may still be putting away its last frame.
            state.listening = false;
            state.monitoring = false;
            state.partial_transcript.clear();
            state.rms_level = 0.0;
            state.waveform.fill(0.0);
        }
        state
    }

    pub fn shutdown(&self) {
        self.speech_guard.cancel_on_barge_in();
        self.listening_flag.store(false, Ordering::SeqCst);
        let _ = self.tx.send(VoiceCmd::Shutdown);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_voice_worker(
    cfg: VoiceConfig,
    hub: SteeringHub,
    cmd_rx: mpsc::Receiver<VoiceCmd>,
    ui: Arc<RwLock<VoiceUiState>>,
    listening_flag: Arc<AtomicBool>,
    mute: MuteState,
    confirm_intercept: Arc<AtomicBool>,
    confirm_transcript: Arc<RwLock<String>>,
    corrector: ContextSpeechCorrector,
    speech_guard: SpeechFeedbackGuard,
) {
    let mut cfg = cfg;
    // Automatic listening on startup is distinct from turning on the mic.
    // Preserve an explicit activation across model reloads and device changes.
    #[cfg(target_os = "linux")]
    let mut user_activated = false;
    loop {
        let Some(next) = run_with_config(
            &cfg,
            &hub,
            &cmd_rx,
            &ui,
            &listening_flag,
            &mute,
            &confirm_intercept,
            &confirm_transcript,
            &corrector,
            &speech_guard,
            #[cfg(target_os = "linux")]
            &mut user_activated,
        ) else {
            break;
        };
        cfg = next;
    }
}

#[allow(clippy::too_many_arguments)]
fn run_with_config(
    cfg: &VoiceConfig,
    hub: &SteeringHub,
    cmd_rx: &mpsc::Receiver<VoiceCmd>,
    ui: &Arc<RwLock<VoiceUiState>>,
    listening_flag: &Arc<AtomicBool>,
    mute: &MuteState,
    confirm_intercept: &Arc<AtomicBool>,
    confirm_transcript: &Arc<RwLock<String>>,
    corrector: &ContextSpeechCorrector,
    speech_guard: &SpeechFeedbackGuard,
    #[cfg(target_os = "linux")] user_activated: &mut bool,
) -> Option<VoiceConfig> {
    speech_guard.set_mode(cfg.feedback_mode);
    let profile = SpeakerProfile::load(&SpeakerProfile::default_path());
    let mut speaker_verifier = SpeakerVerifier::new(
        cfg.speaker_filter_enabled,
        cfg.speaker_threshold,
        profile,
    );
    let mut engine: Option<TranscribeEngine> = None;
    let mut active_backend_label = String::new();
    let mut unloaded_for_idle = false;
    if cfg.enabled {
        match TranscribeEngine::load_for_voice(cfg) {
            Ok(eng) => {
                let label = format!("{} ({})", eng.model_label(), eng.engine());
                tracing::info!("Local STT ready: {}", label);
                active_backend_label = label.clone();
                let mut st = ui.write();
                st.ready = true;
                st.unloaded_idle = false;
                st.reloading = false;
                st.backend_label = label;
                st.last_error = None;
                engine = Some(eng);
            }
            Err(e) => {
                tracing::warn!("Local STT unavailable (text steering still active): {e:#}");
                let mut st = ui.write();
                st.ready = false;
                st.unloaded_idle = false;
                st.reloading = false;
                st.backend_label = "Text mode (local speech model unavailable)".into();
                st.last_error = Some(format!("{e:#}"));
            }
        }
    } else {
        let mut st = ui.write();
        // No model is loaded now, so the Voice button must lead to Settings, not do nothing.
        st.ready = false;
        st.last_error = None;
        st.unloaded_idle = false;
        st.reloading = false;
        st.backend_label = "Voice disabled in settings".into();
    }
    ui.write().revision += 1;

    let mut steerer = IncrementalWordSteerer::new(cfg.steer_word_stride);
    let mut vad: Option<VadEngine> = Some(VadEngine::load_or_fallback(
        Path::new(&cfg.vad_model_path),
        cfg.vad_silence_ms.clamp(380, 1100),
        32,
    ));

    let mut selected_device: Option<String> = cfg.input_device.clone();
    let mut idle_since = Instant::now();

    #[cfg(target_os = "macos")]
    let mut quiet_mic = None;
    #[cfg(target_os = "macos")]
    if engine.is_some() && crate::echo::microphone_allowed() {
        if let Ok(name) = select_input_device(selected_device.as_deref()).and_then(|d| Ok(d.name()?)) {
            prepare_quiet_mic(&mut quiet_mic, &name);
        }
    }

    // Auto-start true always-listening mode as soon as local STT is ready!
    // A settings change reloads this worker, which must not undo a mute.
    if engine.is_some() && cfg.always_listening && !mute.is_muted() {
        listening_flag.store(true, Ordering::SeqCst);
    }

    loop {
        let monitoring = cfg.enabled && (engine.is_some() || unloaded_for_idle)
            && cfg.wake_on_hey_dive && !mute.is_muted();
        if listening_flag.load(Ordering::SeqCst) || monitoring {
            #[cfg(not(target_os = "macos"))]
            let mut early_mic = None;
            // If the STT model was unloaded during idle standby, reload it seamlessly on demand!
            if engine.is_none() && unloaded_for_idle && cfg.enabled {
                // Open the microphone first, so the words spoken while the model loads are kept.
                #[cfg(not(target_os = "macos"))]
                { early_mic = open_mic(selected_device.as_deref(), cfg.raw_microphone).ok(); }
                {
                    let mut st = ui.write();
                    st.reloading = true;
                    st.backend_label = "Loading speech model…".into();
                    st.last_error = None;
                }
                match TranscribeEngine::load_for_voice(cfg) {
                    Ok(eng) => {
                        let label = format!("{} ({})", eng.model_label(), eng.engine());
                        tracing::info!("Reloaded local STT on shortcut wake: {}", label);
                        active_backend_label = label.clone();
                        engine = Some(eng);
                        vad = Some(VadEngine::load_or_fallback(
                            Path::new(&cfg.vad_model_path),
                            cfg.vad_silence_ms.clamp(380, 1100),
                            32,
                        ));
                        unloaded_for_idle = false;
                        let mut st = ui.write();
                        st.ready = true;
                        st.unloaded_idle = false;
                        st.reloading = false;
                        st.backend_label = label;
                    }
                    Err(e) => {
                        tracing::error!("Failed to reload STT model on wake: {e:#}");
                        listening_flag.store(false, Ordering::SeqCst);
                        let mut st = ui.write();
                        unloaded_for_idle = false;
                        st.ready = false;
                        st.reloading = false;
                        st.unloaded_idle = false;
                        st.last_error = Some(format!("Speech reload failed: {e:#}"));
                        continue;
                    }
                }
            }

            let Some(ref mut stt) = engine else {
                listening_flag.store(false, Ordering::SeqCst);
                continue;
            };
            let vad_ref = vad.get_or_insert_with(|| {
                VadEngine::load_or_fallback(
                    Path::new(&cfg.vad_model_path),
                    cfg.vad_silence_ms.clamp(380, 1100),
                    32,
                )
            });

            steerer.reset();
            vad_ref.reset();
            {
                let mut st = ui.write();
                st.listening = false;
                st.partial_transcript.clear();
                st.last_error = None;
            }

            // Keep native device handles here. The same decoder loop can also run
            // against finite 16 kHz recordings without opening a microphone.
            let res = (|| {
                #[cfg(target_os = "macos")]
                crate::echo::ask_for_microphone();
                #[cfg(target_os = "macos")]
                let device = select_input_device(selected_device.as_deref())?;
                #[cfg(target_os = "macos")]
                let dev_name = device.name().unwrap_or_else(|_| "Default Mic".into());
                #[cfg(target_os = "macos")]
                let quiet = {
                    prepare_quiet_mic(&mut quiet_mic, &dev_name);
                    quiet_mic.as_mut().map(|mic| mic.listen()).transpose()?
                };
                #[cfg(target_os = "macos")]
                tracing::trace!(target: "buadive_echo_probe", voice_processing = quiet.is_some(), mic = %dev_name, "capture opened");
                #[cfg(target_os = "macos")]
                let plain = if quiet.is_none() { Some(start_plain_mic(&device, &dev_name, cfg.raw_microphone)?) } else { None };
                #[cfg(not(target_os = "macos"))]
                let (dev_name, plain) = match early_mic.take() {
                    Some(mic) => mic,
                    None => open_mic(selected_device.as_deref(), cfg.raw_microphone)?,
                };
                #[cfg(not(target_os = "macos"))]
                let plain = Some(plain);
                let pcm_rx = plain.as_ref().map(|(_, rx)| rx);
                #[cfg(target_os = "macos")]
                let pcm_rx = quiet.as_ref().map(|mic| mic.audio()).or(pcm_rx);
                let pcm_rx = pcm_rx.ok_or_else(|| anyhow!("no microphone started"))?;
                {
                    let mut state = ui.write();
                    state.mic_name = dev_name;
                    state.listening = listening_flag.load(Ordering::SeqCst);
                    state.monitoring = !state.listening;
                }
                run_continuous_listening(
                    stt,
                    &mut steerer,
                    vad_ref,
                    &hub,
                    &ui,
                    &listening_flag,
                    mute,
                    &confirm_intercept,
                    &confirm_transcript,
                    &cmd_rx,
                    &mut selected_device,
                    cfg.wake_on_hey_dive,
                    pcm_rx,
                    cfg.contextual_correction,
                    corrector,
                    &mut speaker_verifier,
                    speech_guard,
                    #[cfg(target_os = "linux")]
                    user_activated,
                    #[cfg(target_os = "macos")]
                    || quiet.as_ref().is_some_and(|mic| !mic.output_unchanged()),
                )
            })();

            // Changing the microphone or its settings also cuts a sentence short.
            mute.withdraw(hub);
            ui.write().monitoring = false;
            stt.reset();
            idle_since = Instant::now();
            match res {
                Ok(ListenExit::Reload(cfg)) => return Some(cfg),
                Ok(ListenExit::Shutdown) => {
                    let mut st = ui.write();
                    st.listening = false;
                    st.rms_level = 0.0;
                    st.waveform = [0.0; 16];
                    break;
                }
                Ok(ListenExit::SwitchDevice) => {
                    // Immediately re-enter the loop with the newly selected microphone!
                    continue;
                }
                Ok(ListenExit::Muted) => {
                    if !listening_flag.load(Ordering::SeqCst) {
                        ui.write().enrollment_started = None;
                    }
                    #[cfg(target_os = "linux")]
                    { *user_activated = false; }
                    let mut st = ui.write();
                    st.listening = false;
                    st.partial_transcript.clear();
                    st.rms_level = 0.0;
                    st.waveform = [0.0; 16];
                }
                Err(e) => {
                    #[cfg(target_os = "macos")]
                    {
                        quiet_mic = None;
                    }
                    tracing::error!("Always-listening mic stream error: {e:#}");
                    {
                        let mut st = ui.write();
                        st.listening = false;
                        st.rms_level = 0.0;
                        st.waveform = [0.0; 16];
                        st.last_error = Some(format!("Mic error: {e:#}"));
                    }
                    // If user did not mute, retry cleanly after a short backoff (e.g. USB mic reconnect)
                    if monitoring || listening_flag.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
            }
            continue;
        }

        // Idle / muted: block on commands with 0% CPU usage; if `idle_unload_secs > 0` and
        // the STT model is still loaded in RAM, wake once when the timeout expires to free it!
        let cmd_res = if cfg.idle_unload_secs > 0 && engine.is_some() {
            let limit = Duration::from_secs(cfg.idle_unload_secs);
            let remaining = limit.saturating_sub(idle_since.elapsed());
            if remaining.is_zero() {
                Err(mpsc::RecvTimeoutError::Timeout)
            } else {
                cmd_rx.recv_timeout(remaining)
            }
        } else {
            cmd_rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        };

        match cmd_res {
            Ok(VoiceCmd::Reload(cfg)) => return Some(cfg),
            Ok(VoiceCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if engine.take().is_some() {
                    vad = None;
                    unloaded_for_idle = true;
                    tracing::info!(
                        "Unloaded local STT model after {}s of inactivity to save RAM (will reload on shortcut)",
                        cfg.idle_unload_secs
                    );
                    let mut st = ui.write();
                    st.ready = true;
                    st.unloaded_idle = true;
                    st.reloading = false;
                    st.backend_label = if active_backend_label.is_empty() {
                        "Standby (model unloaded to save RAM)".into()
                    } else {
                        format!("{} · Standby (unloaded)", active_backend_label)
                    };
                }
            }
            Ok(VoiceCmd::MonitorFeedback) => {}
            Ok(VoiceCmd::AcceptEveryone) => speaker_verifier.set_enabled(false),
            Ok(VoiceCmd::StartListening) => {
                // A newer mute may already have overtaken this queued start.
                if !listening_flag.load(Ordering::SeqCst) { continue; }
                if engine.is_some() || (unloaded_for_idle && cfg.enabled) {
                    #[cfg(target_os = "linux")]
                    { *user_activated = true; }
                } else {
                    listening_flag.store(false, Ordering::SeqCst);
                }
            }
            Ok(VoiceCmd::SetDevice(dev)) => {
                selected_device = dev;
            }
            Ok(stop @ (VoiceCmd::StopListening | VoiceCmd::FinishListening(_))) => {
                if let VoiceCmd::FinishListening(turn) = stop { mute.close_turn(listening_flag, turn); }
                #[cfg(target_os = "linux")]
                { *user_activated = false; }
                idle_since = Instant::now();
                // The caller already changed the flag. Preserve a newer StartListening.
                let mut st = ui.write();
                st.listening = false;
                st.rms_level = 0.0;
                st.waveform = [0.0; 16];
            }
        }
    }
    None
}

/// Sets up the microphone that leaves out the Mac's own sound. Without it the plain one is used.
#[cfg(target_os = "macos")]
fn prepare_quiet_mic(mic: &mut Option<crate::echo::QuietMic>, name: &str) {
    if mic.as_ref().is_none_or(|m| !m.fits(name)) {
        *mic = None;
        *mic = crate::echo::QuietMic::new(name)
            .inspect_err(|e| tracing::warn!("The Mac's own sound can't be left out of the microphone: {e:#}"))
            .ok();
    }
}

enum ListenExit {
    Reload(VoiceConfig),
    Muted,
    SwitchDevice,
    Shutdown,
}

/// Always use Windows WASAPI's native `default_input_config()` (e.g. 44.1 kHz or 48 kHz)
/// and resample cleanly with `Resampler16k`. Never override rate/channels on WASAPI shared mode!
fn open_default_input_config(
    device: &cpal::Device,
) -> Result<(cpal::StreamConfig, cpal::SampleFormat)> {
    let def = device.default_input_config()?;
    let fmt = def.sample_format();
    Ok((def.into(), fmt))
}

fn build_resampled_input_stream(
    device: &cpal::Device,
    stream_cfg: &cpal::StreamConfig,
    sample_fmt: cpal::SampleFormat,
    pcm_tx: mpsc::SyncSender<Vec<f32>>,
) -> Result<cpal::Stream> {
    let src_rate = stream_cfg.sample_rate.0;
    let channels = stream_cfg.channels as usize;
    let err_fn = |err| tracing::warn!("cpal audio input error: {err}");

    let stream = match sample_fmt {
        cpal::SampleFormat::F32 => {
            let mut resampler = Resampler16k::new(src_rate, channels);
            device.build_input_stream(
                stream_cfg,
                move |data: &[f32], _| {
                    let mono16 = resampler.push_interleaved(data);
                    if !mono16.is_empty() {
                        let _ = pcm_tx.try_send(mono16);
                    }
                },
                err_fn,
                None,
            )?
        }
        cpal::SampleFormat::I16 => {
            let mut resampler = Resampler16k::new(src_rate, channels);
            device.build_input_stream(
                stream_cfg,
                move |data: &[i16], _| {
                    let f32s: Vec<f32> = data.iter().map(|&s| s as f32 / 32768.0).collect();
                    let mono16 = resampler.push_interleaved(&f32s);
                    if !mono16.is_empty() {
                        let _ = pcm_tx.try_send(mono16);
                    }
                },
                err_fn,
                None,
            )?
        }
        cpal::SampleFormat::U16 => {
            let mut resampler = Resampler16k::new(src_rate, channels);
            device.build_input_stream(
                stream_cfg,
                move |data: &[u16], _| {
                    let f32s: Vec<f32> = data
                        .iter()
                        .map(|&s| (s as f32 - 32768.0) / 32768.0)
                        .collect();
                    let mono16 = resampler.push_interleaved(&f32s);
                    if !mono16.is_empty() {
                        let _ = pcm_tx.try_send(mono16);
                    }
                },
                err_fn,
                None,
            )?
        }
        other => return Err(anyhow!("unsupported mic sample format {:?}", other)),
    };
    Ok(stream)
}

/// Keeps the microphone on until it is dropped.
enum OpenMic {
    Shared { _stream: cpal::Stream },
    #[cfg(windows)]
    Raw { _mic: crate::raw_mic::RawMic },
}

/// Starts the microphone without the driver's effects.
#[cfg(windows)]
fn start_raw_mic(dev_name: &str) -> Result<(OpenMic, mpsc::Receiver<Vec<f32>>)> {
    let (pcm_tx, pcm_rx) = mpsc::sync_channel::<Vec<f32>>(1024);
    let mic = crate::raw_mic::RawMic::open(dev_name, move |rate, channels| {
        let mut resampler = Resampler16k::new(rate, channels);
        move |data: &[f32]| {
            let mono16 = resampler.push_interleaved(data);
            if !mono16.is_empty() {
                let _ = pcm_tx.try_send(mono16);
            }
        }
    })?;
    tracing::info!(
        "Always-listening mic started without driver effects: {} ({}Hz, {}ch)",
        dev_name, mic.sample_rate, mic.channels
    );
    Ok((OpenMic::Raw { _mic: mic }, pcm_rx))
}

/// Starts the chosen microphone and returns its name.
#[cfg(not(target_os = "macos"))]
fn open_mic(selected: Option<&str>, raw: bool) -> Result<(String, (OpenMic, mpsc::Receiver<Vec<f32>>))> {
    let device = select_input_device(selected)?;
    let name = device.name().unwrap_or_else(|_| "Default Mic".into());
    let mic = start_plain_mic(&device, &name, raw)?;
    Ok((name, mic))
}

/// Starts the microphone as it is, with whatever it hears.
#[cfg_attr(not(windows), allow(unused_variables))]
fn start_plain_mic(device: &cpal::Device, dev_name: &str, raw: bool) -> Result<(OpenMic, mpsc::Receiver<Vec<f32>>)> {
    #[cfg(windows)]
    if raw {
        match start_raw_mic(dev_name) {
            Ok(mic) => return Ok(mic),
            Err(e) => tracing::warn!("Using the microphone with the driver's effects: {e:#}"),
        }
    }
    let (stream_cfg, sample_fmt) = open_default_input_config(device)?;
    let src_rate = stream_cfg.sample_rate.0;
    let channels = stream_cfg.channels as usize;

    tracing::info!(
        "Always-listening mic started: {} ({}Hz, {}ch, {:?})",
        dev_name,
        src_rate,
        channels,
        sample_fmt
    );
    // Audio arrives in chunks of about 10 ms and is dropped once this is full. Qwen3 can take seconds
    // to decode a long window on a slow CPU, so keep about 10 s.
    let (pcm_tx, pcm_rx) = mpsc::sync_channel::<Vec<f32>>(1024);
    let stream = build_resampled_input_stream(device, &stream_cfg, sample_fmt, pcm_tx)?;
    stream.play()?;
    Ok((OpenMic::Shared { _stream: stream }, pcm_rx))
}

/// Runs ONE continuous always-listening mic session across unlimited utterances until muted, device-switched, or shutdown.
#[allow(clippy::too_many_arguments)]
fn run_continuous_listening(
    stt: &mut TranscribeEngine,
    steerer: &mut IncrementalWordSteerer,
    vad: &mut VadEngine,
    hub: &SteeringHub,
    ui: &Arc<RwLock<VoiceUiState>>,
    listening_flag: &Arc<AtomicBool>,
    mute: &MuteState,
    confirm_intercept: &Arc<AtomicBool>,
    confirm_transcript: &Arc<RwLock<String>>,
    cmd_rx: &mpsc::Receiver<VoiceCmd>,
    selected_device: &mut Option<String>,
    wake_enabled: bool,
    pcm_rx: &mpsc::Receiver<Vec<f32>>,
    contextual_correction: bool,
    corrector: &ContextSpeechCorrector,
    speaker_verifier: &mut SpeakerVerifier,
    speech_guard: &SpeechFeedbackGuard,
    #[cfg(target_os = "linux")] user_activated: &mut bool,
    #[cfg(target_os = "macos")] output_changed: impl Fn() -> bool,
) -> Result<ListenExit> {
    // On macOS the voice-processed mic can hear a new command during a reply.
    // Standby still handles only its existing local controls.
    let suppress_playback = |standby| {
        (standby || !cfg!(target_os = "macos")) && speech_guard.suppress_commands()
    };
    let is_playback_echo = |heard: &str, is_stop| {
        !cfg!(target_os = "macos") && speech_guard.is_likely_self_echo(heard, is_stop)
    };
    let mut acc: Vec<f32> = Vec::with_capacity(4096);
    // Ephemeral timestamped ring buffer (~1.5s) replays only unconsumed frames across barge-in boundaries
    let mut ring = AudioRingBuffer::new(48);
    let mut utterance_pcm: Vec<f32> = Vec::with_capacity(16_000);
    let session_clock = Instant::now();
    let session = crate::steerer::next_session();
    let mut utterance = session;
    let mut utterance_onset_ms: Option<u64> = None;
    let mut last_voiced_ms: Option<u64> = None;
    let mut bare_stop = None;
    let mut session_samples_16k: u64 = 0;
    let mut speech_epoch = hub.cancel_epoch();
    #[cfg(target_os = "linux")]
    let mut active_at_onset = false;
    #[cfg(target_os = "linux")]
    let mut partials = PartialCapture { hub, event: None, prepared: false };
    let mut stream_active = false;
    let mut last_partial = String::new();
    let mut speech_frames = 0usize;
    let mut quiet_frames = 0usize;
    let mut exit_reason = ListenExit::Muted;
    let silence_limit = vad.silence_limit_frames();
    let fuzzy_names = stt.allows_fuzzy_names();
    let mut missed = 0;
    #[cfg(target_os = "macos")]
    let mut output_checked = Instant::now();

    let mut standby = !listening_flag.load(Ordering::SeqCst);
    let mut playback = false;
    // Said while holding the shortcut, after "Hey Dive" or right after opening the microphone.
    let mut for_us = false;
    let mut woken_at = Instant::now();
    macro_rules! clear_utterance { () => {{
        stt.reset();
        steerer.reset();
        vad.reset_utterance();
        utterance_pcm.clear();
        utterance_onset_ms = None;
        last_voiced_ms = None;
        last_partial.clear();
        stream_active = false;
        speech_frames = 0;
        quiet_frames = 0;
    }}; }
    loop {
        let mut finish = false;
        let enrollment = ui.read().enrollment_started;
        if enrollment.is_some_and(|start| start.elapsed() > Duration::from_secs(15)) {
            let mut state = ui.write();
            state.enrollment_started = None;
            state.enrollment_result = Some("Recording timed out. Try again.".into());
            listening_flag.store(false, Ordering::SeqCst);
            return Ok(ListenExit::Muted);
        }
        let mut switch_now = false;
        while let Ok(c) = cmd_rx.try_recv() {
            match c {
                VoiceCmd::Reload(cfg) => return Ok(ListenExit::Reload(cfg)),
                VoiceCmd::MonitorFeedback => {}
                VoiceCmd::AcceptEveryone => speaker_verifier.set_enabled(false),
                VoiceCmd::Shutdown => {
                    switch_now = true;
                    exit_reason = ListenExit::Shutdown;
                    listening_flag.store(false, Ordering::SeqCst);
                }
                VoiceCmd::FinishListening(turn) => {
                    // Something else has closed the microphone already.
                    if !listening_flag.load(Ordering::SeqCst) { continue; }
                    mute.close_turn(listening_flag, turn);
                    ui.write().listening = listening_flag.load(Ordering::SeqCst);
                    finish = true;
                    break;
                }
                VoiceCmd::StopListening => {
                    // Reset this utterance even when an unmute is already queued.
                    return Ok(ListenExit::Muted);
                }
                VoiceCmd::SetDevice(dev) => {
                    *selected_device = dev;
                    exit_reason = ListenExit::SwitchDevice;
                    switch_now = true;
                }
                VoiceCmd::StartListening => {
                    #[cfg(target_os = "linux")]
                    { *user_activated = true; }
                }
            }
        }
        // Opening the microphone again here would lose the first words after the press. What standby
        // heard is dropped, except for the moment before the press.
        if standby && !switch_now && (finish || listening_flag.load(Ordering::SeqCst)) {
            mute.speaking.store(0, Ordering::SeqCst);
            clear_utterance!();
            ring.keep_last(PRESS_LEAD_FRAMES);
            standby = false;
            show_standby(ui, false);
        }
        if !standby && !finish && !stream_active && woken_at.elapsed() >= REQUEST_WAIT
            && !confirm_intercept.load(Ordering::SeqCst) && mute.end_request(listening_flag)
        {
            standby = true;
            show_standby(ui, true);
        }
        if switch_now
            || (!finish && standby == listening_flag.load(Ordering::SeqCst))
            || (!finish && standby && !wake_enabled && !speech_guard.is_speaking())
        {
            break;
        }

        #[cfg(target_os = "macos")]
        if !stream_active && output_checked.elapsed() >= Duration::from_secs(1) {
            output_checked = Instant::now();
            if output_changed() {
                exit_reason = ListenExit::SwitchDevice;
                break;
            }
        }

        // The last words before the release may still be waiting here while an earlier part is decoded.
        let chunk = if finish {
            let mut rest = pcm_rx.try_iter().flatten().collect::<Vec<f32>>();
            let pad = 512 - (acc.len() + rest.len()) % 512;
            rest.resize(rest.len() + pad, 0.0);
            rest
        } else {
            match pcm_rx.recv_timeout(Duration::from_millis(35)) {
                Ok(c) => {
                    missed = 0;
                    c
                }
                // Sound arrives even in a silent room, so a long gap means the microphone is gone.
                Err(mpsc::RecvTimeoutError::Timeout) if cfg!(target_os = "macos") && missed >= 100 => {
                    return Err(anyhow!("the microphone stopped sending sound"));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    missed += 1;
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        };

        acc.extend_from_slice(&chunk);
        while acc.len() >= 512 {
            let frame: Vec<f32> = acc.drain(..512).collect();
            session_samples_16k = session_samples_16k.saturating_add(512);
            let (voiced, rms, _prob, ended) = vad.process(&frame);
            let now_ms = session_clock.elapsed().as_millis() as u64;
            if voiced {
                last_voiced_ms = Some(now_ms);
            }
            let frame_seq = ring.push(now_ms, rms, voiced, frame.clone());

            if !standby {
                let mut st = ui.write();
                if voiced { st.last_voice_frame = Some(Instant::now()); }
                st.rms_level = rms;
                st.waveform.rotate_left(1);
                st.waveform[15] = (rms * 32.0).clamp(0.06, 1.0);
            }

            if !stream_active {
                if voiced {
                    playback = suppress_playback(standby);
                    stt.begin_stream()?;
                    stream_active = true;
                    utterance = crate::steerer::next_session();
                    mute.speaking.store(utterance, Ordering::SeqCst);
                    utterance_onset_ms = Some(now_ms);
                    last_voiced_ms = Some(now_ms);
                    utterance_pcm.clear();
                    speech_epoch = hub.cancel_epoch();
                    for_us = false;
                    #[cfg(target_os = "linux")]
                    {
                        active_at_onset = hub.task_active();
                        partials.prepared = false;
                    }
                    steerer.reset();
                    last_partial.clear();
                    speech_frames = 0;
                    quiet_frames = 0;
                    bare_stop = None;

                    // Replay ONLY unconsumed ring frames (up to 14 frames / ~448ms) so opening
                    // interruption syllables ("no, Ahmed") are never clipped or double-fed!
                    let lead = ring.take_unconsumed_pcm(14);
                    if !lead.is_empty() {
                        if utterance_pcm.len() < 48_000 {
                            utterance_pcm.extend_from_slice(&lead);
                        }
                        let _ = stt.feed_voiced(&lead, true);
                        // Current frame was included in `lead`, skip feeding it twice!
                        speech_frames += 1;
                        quiet_frames = 0;
                        continue;
                    }
                } else {
                    continue;
                }
            }

            speech_frames += 1;
            if voiced {
                quiet_frames = 0;
            } else {
                quiet_frames += 1;
            }
            ring.mark_consumed(frame_seq);
            if voiced && utterance_pcm.len() < 48_000 {
                utterance_pcm.extend_from_slice(&frame);
            }

            // Feed clean un-distorted 16kHz PCM directly to local STT (Moonshine's CMVN frontend
            // and Nemotron's log-mel frontend handle low-RMS mics cleanly without pumping AGC).
            playback |= suppress_playback(standby);
            if let Ok(text) = stt.feed_voiced(&frame, voiced) {
                // A mute can arrive while the GPU is decoding a partial. Standby and a released
                // shortcut are not listening either, but their sentence still counts.
                if !mute.hears(utterance) { return Ok(ListenExit::Muted); }
                // D4.1 §2: Preserve trailing decoder boundary information BEFORE trimming!
                let had_trailing_ws = text.ends_with(char::is_whitespace);
                let trimmed = text.trim();
                #[cfg(target_os = "macos")]
                if !trimmed.is_empty() && trimmed != last_partial {
                    tracing::trace!(target: "buadive_echo_probe", utterance, playback, text = %trimmed, "ASR partial before filtering");
                }
                if standby || playback {
                    // No partial transcript, steering, confirmations or cancel in standby.
                    if !trimmed.is_empty() && trimmed != last_partial {
                        last_partial = trimmed.to_owned();
                        if playback && matches!(local_control(trimmed), Some(MonitorAction::Silence)) {
                            speech_guard.cancel_on_barge_in();
                        }
                    }
                } else if !trimmed.is_empty() && trimmed != last_partial {
                    #[cfg(target_os = "linux")]
                    let previous = std::mem::take(&mut last_partial);
                    last_partial = trimmed.to_string();
                    #[cfg(not(target_os = "linux"))]
                    {
                        let mut state = ui.write();
                        state.partial_transcript = last_partial.clone();
                        state.filtered = None;
                        state.aside = None;
                    }
                    for_us |= mute.is_addressed();

                    let confirming = confirm_intercept.load(Ordering::Relaxed);
                    let stop = !confirming && is_immediate_stop(&last_partial);
                    // "Please stop" can still become "please stop listening", which only mutes.
                    bare_stop = (stop && ends_with_stop(&last_partial)).then_some(speech_frames);
                    let blocked = enrollment.is_some() || confirming || stop || speaker_verifier.requires_verification()
                        || is_playback_echo(&last_partial, false)
                        || speech_epoch != hub.cancel_epoch();
                    #[cfg(target_os = "linux")]
                    let steering = partials.on_partial(ui, steerer, &previous, trimmed, PartialFrame {
                        blocked,
                        user_activated: *user_activated,
                        active_at_onset,
                        speech_epoch,
                        session,
                        utterance,
                        session_samples_16k,
                        utterance_onset_ms,
                        last_voiced_ms,
                    });
                    // Words that may be for someone else wait for the whole sentence.
                    #[cfg(not(target_os = "linux"))]
                    let steering = !blocked && (!cfg!(windows) || for_us || crate::audience::clear_request(&last_partial));

                    // While the confirmation card is waiting for a spoken Yes/No, route speech
                    // exclusively to the confirm prompt without launching a separate agent task.
                    if confirming {
                        *confirm_transcript.write() = last_partial.clone();
                    } else if stop && bare_stop.is_none() {
                        if !cfg!(target_os = "linux") || speech_epoch == hub.cancel_epoch() {
                            #[cfg(target_os = "linux")]
                            tracing::info!("Voice cancel keyword detected");
                            #[cfg(not(target_os = "linux"))]
                            tracing::info!("Voice cancel keyword detected: {:?}", last_partial);
                            hub.request_cancel();
                        }
                    } else if steering {
                        let corrected_out = if contextual_correction {
                            corrector.correct_with(&last_partial, fuzzy_names)
                        } else {
                            crate::corrector::CorrectionOutcome {
                                raw_transcript: last_partial.clone(),
                                corrected: last_partial.clone(),
                                applied_replacements: Vec::new(),
                            }
                        };
                        let steerer_input = if had_trailing_ws
                            && !corrected_out.corrected.ends_with(char::is_whitespace)
                        {
                            format!("{} ", corrected_out.corrected)
                        } else {
                            corrected_out.corrected.clone()
                        };
                        loop {
                            // Keep the whole completed phrase when deciding whether
                            // an active task should be interrupted. A three-word
                            // prefix can lose the action in "and then please open…".
                            let (decision, signal) = steerer.on_partial_adaptive(
                                &steerer_input, cfg!(target_os = "linux"),
                            );
                            match decision {
                                SteerDecision::Stop { .. } => {
                                    hub.request_cancel();
                                    break;
                                }
                                SteerDecision::Hold { raw } => {
                                    hub.hold_for_speech(utterance);
                                    let mut ev = SteerEvent::voice_partial(raw.clone(), raw, 1)
                                        .in_session(session)
                                        .in_utterance(utterance)
                                        .with_revision(steerer.revision())
                                        .with_intent_generation(hub.intent_generation())
                                        .with_audio_sample_offset(session_samples_16k)
                                        .with_signal(SteerSignal::Hold)
                                        .with_raw_transcript(corrected_out.raw_transcript.clone());
                                    if let Some(onset) = utterance_onset_ms {
                                        ev = ev.with_speech_onset_ms(onset);
                                    }
                                    if let Some(lv) = last_voiced_ms {
                                        ev = ev.with_last_voiced_ms(lv);
                                        ev.spoken_at = Some(session_clock + Duration::from_millis(lv));
                                    }
                                    #[cfg(target_os = "linux")]
                                    { ev.queued_epoch = Some(speech_epoch); }
                                    hub.send(ev);
                                    break;
                                }
                                SteerDecision::PrepareSession { raw } => {
                                    #[cfg(target_os = "linux")]
                                    let raw = { let _ = raw; String::new() };
                                    let mut ev = SteerEvent::prepare_session(raw)
                                        .in_session(session)
                                        .in_utterance(utterance)
                                        .with_audio_sample_offset(session_samples_16k);
                                    if let Some(onset) = utterance_onset_ms {
                                        ev = ev.with_speech_onset_ms(onset);
                                    }
                                    #[cfg(target_os = "linux")]
                                    { ev.queued_epoch = Some(speech_epoch); }
                                    hub.send(ev);
                                    break;
                                }
                                SteerDecision::EmitPartial {
                                    full,
                                    delta,
                                    word_count,
                                    ..
                                } => {
                                    // A stride can cut a valid longer hypothesis down to
                                    // just the name and an unstable word. Re-evaluate the
                                    // actual dispatched text before the planner sees it.
                                    #[cfg(target_os = "linux")]
                                    if !crate::audience::can_steer_early(&full, hub.task_active())
                                    {
                                        steerer.reset();
                                        break;
                                    }
                                    tracing::info!(
                                        "Voice steer ({} words, {:?}, rev={}): full={:?} delta={:?}",
                                        word_count,
                                        signal,
                                        steerer.revision(),
                                        full,
                                        delta
                                    );
                                    let mut ev = SteerEvent::voice_partial(full, delta, word_count)
                                        .in_session(session)
                                        .in_utterance(utterance)
                                        .with_revision(steerer.revision())
                                        .with_intent_generation(hub.intent_generation())
                                        .with_prefix_tail(
                                            steerer.stable_prefix(),
                                            steerer.provisional_tail(),
                                        )
                                        .with_audio_sample_offset(session_samples_16k)
                                        .with_signal(signal)
                                        .with_raw_transcript(corrected_out.raw_transcript.clone());
                                    if let Some(onset) = utterance_onset_ms {
                                        ev = ev.with_speech_onset_ms(onset);
                                    }
                                    if let Some(lv) = last_voiced_ms {
                                        ev = ev.with_last_voiced_ms(lv);
                                        ev.spoken_at = Some(session_clock + Duration::from_millis(lv));
                                    }
                                    #[cfg(target_os = "linux")]
                                    partials.send_partial(ev, speech_epoch);
                                    #[cfg(not(target_os = "linux"))]
                                    hub.send(ev);
                                }
                                SteerDecision::None | SteerDecision::Finalize { .. } => break,
                            }
                        }
                    }
                }
            }

            // A short pause after "stop" means that was all. So does a recognizer that adds nothing.
            if let Some(heard_at) = bare_stop {
                if quiet_frames >= 4 || speech_frames - heard_at >= 20 {
                    bare_stop = None;
                    if speech_epoch == hub.cancel_epoch() {
                        tracing::info!("Voice cancel keyword detected");
                        hub.request_cancel();
                    }
                }
            }

            // Wall-clock gaps between recognizer updates are not pauses. On a
            // loaded CPU, several voiced frames can share the same transcript.
            // Thirteen consecutive silent 32 ms frames. Keep the configured
            // pause for dictation, incomplete commands and in-flight changes.
            // Still run the normal speaker, audience, echo and epoch checks.
            #[cfg(target_os = "linux")]
            let navigation_done = !active_at_onset && quiet_frames == 13 && silence_limit == 780 / 32
                && !confirm_intercept.load(Ordering::Relaxed) && !hub.task_active()
                && !steerer.has_started() && stt.decoded_through_pause()
                && !crate::audience::side_conversation(&last_partial)
                && hub.accepts_short_pause(&last_partial);
            #[cfg(not(target_os = "linux"))]
            let navigation_done = false;
            let vad_done = ended || quiet_frames >= silence_limit || navigation_done;
            let max_len = speech_frames >= 900;
            if (finish && acc.len() < 512) || vad_done || max_len {
                let final_text = stt.finalize().unwrap_or_else(|_| last_partial.clone());
                if !mute.finish(utterance) { return Ok(ListenExit::Muted); }
                let chosen_raw = if final_text.trim().is_empty() {
                    last_partial.trim().to_string()
                } else {
                    final_text.trim().to_string()
                };

                // A playback or standby utterance stays isolated even if playback ends
                // or the shortcut changes mode while the final decode is in progress.
                if ui.read().enrollment_started.is_some() && !standby {
                    let mut sample = speaker_verifier.empty_for_enrollment();
                    let result = sample.enroll_sample("Local user", &utterance_pcm)
                        .and_then(|_| sample.profile().unwrap().save(&SpeakerProfile::default_path()));
                    let mut state = ui.write();
                    state.enrollment_started = None;
                    state.partial_transcript.clear();
                    state.enrollment_result = Some(match result {
                        Ok(()) => {
                            *speaker_verifier = sample;
                            "Voice profile saved. Enable Filter other voices to use it.".into()
                        }
                        Err(e) => format!("Could not enroll: {e}"),
                    });
                    listening_flag.store(false, Ordering::SeqCst);
                    return Ok(ListenExit::Muted);
                }
                let mut chosen_raw = chosen_raw;
                if classify_speech_signal(&chosen_raw) != SteerSignal::Hold {
                    hub.release_hold(utterance);
                }
                let monitored = playback || suppress_playback(standby);
                #[cfg(target_os = "macos")]
                tracing::trace!(target: "buadive_echo_probe", utterance, playback = monitored, text = %chosen_raw, "ASR final before filtering");
                if standby || monitored {
                    let may_wake = standby && wake_enabled && !monitored
                        && !confirm_intercept.load(Ordering::SeqCst)
                        && !listening_flag.load(Ordering::SeqCst)
                        && speech_epoch == hub.cancel_epoch();
                    let action = if monitored && crate::speech_out::sounds_like_shush(&chosen_raw, &utterance_pcm) {
                        MonitorAction::Silence
                    } else {
                        monitor_action(&chosen_raw, may_wake, || {
                            let accepted = speaker_verifier.verify(&utterance_pcm, false).should_accept_for_capture();
                            ui.write().filtered = (!accepted).then(|| (Instant::now(), String::new()));
                            accepted
                        })
                    };
                    chosen_raw.clear();
                    match action {
                        MonitorAction::Ignore => {}
                        MonitorAction::Silence => { speech_guard.cancel_on_barge_in(); }
                        MonitorAction::Hide => { hub.send_app_commands(&[buadive_core::AppCommand::HideOutput]); }
                        MonitorAction::Wake(command) => {
                            standby = false;
                            woken_at = Instant::now();
                            mute.open_for(listening_flag, OpenFor::OneRequest);
                            show_standby(ui, false);
                            #[cfg(target_os = "linux")]
                            { *user_activated = true; }
                            hub.send(SteerEvent::prepare_session(""));
                            chosen_raw = command;
                        }
                    }
                }

                // A task can end while the final decode is still running.
                // An aside heard during that task must not become a new goal.
                #[cfg(target_os = "linux")]
                let in_audience = |text| crate::audience::accept_final(text, active_at_onset || hub.task_active());
                for_us |= finish || (!standby && mute.is_addressed());
                #[cfg(windows)]
                let in_audience = |text: &str| for_us || is_cancel_command(text) || crate::audience::short_answer(text, false)
                    || crate::audience::accept_overheard(text, hub.task_active());
                #[cfg(not(any(windows, target_os = "linux")))]
                let in_audience = |_: &str| true;
                // The microphone closes after one request, but not in the middle of a sentence.
                let mut answered = false;

                if confirm_intercept.load(Ordering::Relaxed) {
                    if !chosen_raw.is_empty() {
                        *confirm_transcript.write() = chosen_raw.clone();
                        let mut st = ui.write();
                        st.last_heard = chosen_raw;
                        st.partial_transcript.clear();
                    } else {
                        ui.write().partial_transcript.clear();
                    }
                } else if cfg!(target_os = "linux") && is_cancel_command(&chosen_raw) {
                    answered = true;
                    if speech_epoch == hub.cancel_epoch() { hub.request_cancel(); }
                } else if !chosen_raw.is_empty() && in_audience(&chosen_raw)
                    && (!is_filler_noise(&chosen_raw) || (cfg!(windows) && crate::audience::short_answer(&chosen_raw, for_us)))
                {
                    let is_stop = !cfg!(target_os = "linux") && is_cancel_command(&chosen_raw);
                    let spk = speaker_verifier.verify(&utterance_pcm, is_stop);
                    let echo = is_playback_echo(&chosen_raw, is_stop);
                    let corr = if contextual_correction {
                        corrector.correct_with(&chosen_raw, fuzzy_names)
                    } else {
                        crate::corrector::CorrectionOutcome {
                            raw_transcript: chosen_raw.clone(),
                            corrected: chosen_raw.clone(),
                            applied_replacements: Vec::new(),
                        }
                    };
                    let chosen = corr.corrected;
                    #[cfg(not(target_os = "linux"))]
                    {
                        tracing::info!(
                            "Voice utterance finalized: {:?} (speaker={:?}, echo={})",
                            chosen,
                            spk,
                            echo
                        );
                        let mut st = ui.write();
                        if echo || spk.should_accept_for_capture() {
                            st.last_heard = chosen.clone();
                            st.filtered = None;
                        } else {
                            // Say so. The words were already on screen, so silence looked like a fault.
                            st.filtered = Some((Instant::now(), chosen.clone()));
                        }
                        st.partial_transcript.clear();
                    }
                    answered = !echo && spk.should_accept_for_capture() && !crate::audience::unfinished(&chosen_raw);
                    if is_stop {
                        hub.request_cancel();
                    } else if echo || !spk.should_accept_for_capture() {
                        tracing::debug!("Ignored utterance (echo={} speaker={:?})", echo, spk);
                    } else if !steerer.has_started() && speech_epoch == hub.cancel_epoch()
                        && hub.route_saved_command(&chosen_raw)
                    {
                        // Handle locally after speaker and echo checks, before agent dispatch.
                    } else if let Some(commands) = buadive_core::app_command::parse(&chosen_raw)
                        .filter(|_| !steerer.has_started())
                    {
                        // Before the check for a cancel, because "Stop" may be heard before "listening".
                        tracing::info!("App commands: {commands:?}");
                        hub.send_app_commands(&commands);
                    } else if speech_epoch != hub.cancel_epoch() {
                        // Stop must also suppress a late confirmation after cancellation.
                    } else if let Some(fin) = steerer.finalize_utterance(&chosen) {
                        #[cfg(target_os = "linux")]
                        { ui.write().last_heard = chosen.clone(); }
                        let mut ev = final_event(fin)
                            .in_session(session)
                            .in_utterance(utterance)
                            .with_intent_generation(hub.intent_generation())
                            .with_audio_sample_offset(session_samples_16k)
                            .with_raw_transcript(corr.raw_transcript);
                        if let Some(onset) = utterance_onset_ms {
                            ev = ev.with_speech_onset_ms(onset);
                        }
                        if let Some(lv) = last_voiced_ms {
                            ev = ev.with_last_voiced_ms(lv);
                            ev.spoken_at = Some(session_clock + Duration::from_millis(lv));
                        }
                        ev.overheard = cfg!(windows) && !for_us && !crate::audience::clear_request(&chosen);
                        #[cfg(target_os = "linux")]
                        partials.send_final(ev, speech_epoch);
                        #[cfg(not(target_os = "linux"))]
                        hub.send(ev);
                    }
                } else if !cfg!(target_os = "linux") {
                    let mut st = ui.write();
                    st.partial_transcript.clear();
                    // Say so. The words were on screen, so silence would look like a fault.
                    if !standby && !is_filler_noise(&chosen_raw) { st.aside = Some((Instant::now(), chosen_raw)); }
                }
                #[cfg(target_os = "linux")]
                {
                    partials.finish();
                    ui.write().partial_transcript.clear();
                }

                // Reset only this utterance and keep listening, unless the microphone was open for one request.
                clear_utterance!();
                if answered && mute.end_request(listening_flag) {
                    standby = true;
                    show_standby(ui, true);
                }
            }
        }
        // The shortcut may be down again already. Otherwise go on waiting for "Hey Dive".
        if finish && !listening_flag.load(Ordering::SeqCst) {
            if !wake_enabled || mute.is_muted() { break; }
            clear_utterance!();
            mute.speaking.store(0, Ordering::SeqCst);
            standby = true;
            show_standby(ui, true);
        }
    }

    Ok(exit_reason)
}

#[test]
fn a_finished_question_of_small_words_is_a_request() {
    for text in ["What is this?", "What does this mean?", "Yes", "Do it"] {
        assert_eq!(classify_speech_signal(text), SteerSignal::PrepareSession, "{text}");
        let fin = IncrementalWordSteerer::new(3).finalize_utterance(text).unwrap();
        assert_eq!(final_event(fin).signal, SteerSignal::Speech, "{text}");
    }
}

#[test]
fn a_late_release_cannot_close_a_newer_press() {
    let (engine, rx) = engine_without_a_worker(SteeringHub::new());
    engine.stop_listening();
    while rx.try_recv().is_ok() {}
    assert!(!engine.hold_to_talk());
    engine.finish_listening();
    // Pressed again before the capture thread got to the release.
    assert!(!engine.hold_to_talk(), "the microphone is closing, so this is a new press");
    let turns = rx.try_iter().filter_map(|c| match c { VoiceCmd::FinishListening(turn) => Some(turn), _ => None }).collect::<Vec<_>>();
    engine.mute.close_turn(&engine.listening_flag, turns[0]);
    assert!(engine.is_listening());
    engine.finish_listening();
    let Some(VoiceCmd::FinishListening(turn)) = rx.try_iter().last() else { panic!("no release") };
    engine.mute.close_turn(&engine.listening_flag, turn);
    assert!(!engine.is_listening() && engine.is_muted(), "releasing restores mute");
}

#[test]
fn a_tap_keeps_the_microphone_open_and_remembers_mute() {
    let (engine, _rx) = engine_without_a_worker(SteeringHub::new());
    engine.mute.wake_word.store(true, Ordering::SeqCst);
    engine.mute();
    assert!(!engine.hold_to_talk());
    engine.keep_listening();
    assert!(engine.is_listening() && !engine.is_muted() && engine.mute.is_addressed(), "the first words belong to the tap");
    engine.mute.opening.lock().at = Instant::now().checked_sub(JUST_OPENED);
    assert!(!engine.mute.is_addressed());
    assert!(!engine.mute.end_request(&engine.listening_flag), "only Hey Dive is for one request");
    assert!(engine.hold_to_talk() && engine.mute.is_addressed());
    engine.finish_listening();
    assert!(engine.is_muted(), "it was muted before the tap");
}

#[test]
fn hey_dive_opens_the_microphone_for_one_request() {
    let (engine, _rx) = engine_without_a_worker(SteeringHub::new());
    engine.mute.wake_word.store(true, Ordering::SeqCst);
    engine.mute.open_for(&engine.listening_flag, OpenFor::OneRequest);
    assert!(engine.mute.end_request(&engine.listening_flag) && !engine.is_listening() && !engine.is_muted());
    // Pressing the shortcut in between makes it stay.
    engine.mute.open_for(&engine.listening_flag, OpenFor::OneRequest);
    engine.unmute();
    assert!(!engine.mute.end_request(&engine.listening_flag) && engine.is_listening());
}

fn show_standby(ui: &RwLock<VoiceUiState>, standby: bool) {
    let mut state = ui.write();
    state.monitoring = standby;
    state.listening = !standby;
    if standby {
        state.partial_transcript.clear();
        state.rms_level = 0.0;
        state.waveform.fill(0.0);
    }
}

// Preserve the revision allocated before reset. An unchanged partial needs
// one explicit end, so pending work can finish without scheduling it again.
fn final_event(fin: crate::steerer::FinalizedSpeech) -> SteerEvent {
    if fin.text_changed {
        // The filler check has passed, so this is a request, even if it consists of small words like
        // "What is this?". The app takes a PrepareSession for the start of a sentence and drops it.
        let sig = match classify_speech_signal(&fin.full) {
            SteerSignal::PrepareSession => SteerSignal::Speech,
            signal => signal,
        };
        SteerEvent::voice_final(fin.full, fin.word_count)
            .with_revision(fin.revision)
            .with_signal(sig)
    } else {
        SteerEvent::utterance_end(fin.full, fin.word_count, fin.revision)
    }
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy)]
struct PartialFrame {
    blocked: bool,
    user_activated: bool,
    active_at_onset: bool,
    speech_epoch: u64,
    session: u64,
    utterance: u64,
    session_samples_16k: u64,
    utterance_onset_ms: Option<u64>,
    last_voiced_ms: Option<u64>,
}

#[cfg(target_os = "linux")]
struct PartialCapture<'a> {
    hub: &'a SteeringHub,
    event: Option<SteerEvent>,
    prepared: bool,
}

#[cfg(target_os = "linux")]
impl PartialCapture<'_> {
    /// Return true only for normal adaptive steering. An idle, unaddressed
    /// request may dispatch one local prerequisite, never the entire partial.
    fn on_partial(
        &mut self,
        ui: &RwLock<VoiceUiState>,
        steerer: &mut IncrementalWordSteerer,
        previous: &str,
        text: &str,
        frame: PartialFrame,
    ) -> bool {
        use crate::audience;
        let active = self.hub.task_active();
        let blocked = frame.blocked || frame.speech_epoch != self.hub.cancel_epoch();
        if !blocked && audience::show_partial(text, active, frame.user_activated) {
            ui.write().partial_transcript = text.to_owned();
        } else {
            ui.write().partial_transcript.clear();
        }
        if blocked || self.event.is_some() {
            return false;
        }
        if active || audience::addressed(text) {
            return audience::can_steer_early(text, active);
        }
        if frame.active_at_onset || steerer.has_started() || !audience::direct_request(text) {
            return false;
        }
        if !self.prepared {
            // Warm readiness without disclosing speculative text to a planner.
            let mut ev = SteerEvent::prepare_session("");
            ev.queued_epoch = Some(frame.speech_epoch);
            self.hub.send(ev);
            self.prepared = true;
        }
        if let Some(head) = audience::navigation_head(previous, text, frame.user_activated)
            && self.hub.accepts_early_navigation(&head)
            && let (SteerDecision::EmitPartial { full, delta, word_count, .. }, _) =
                steerer.on_partial_adaptive(&format!("{head} "), true)
            && full == head
        {
            let mut ev = SteerEvent::voice_partial(full, delta, word_count)
                .in_session(frame.session)
                .in_utterance(frame.utterance)
                .with_revision(steerer.revision())
                .with_intent_generation(self.hub.intent_generation())
                .with_audio_sample_offset(frame.session_samples_16k)
                .with_signal(SteerSignal::DirectLocal);
            if let Some(t) = frame.utterance_onset_ms { ev = ev.with_speech_onset_ms(t); }
            if let Some(t) = frame.last_voiced_ms { ev = ev.with_last_voiced_ms(t); }
            ev.queued_epoch = Some(frame.speech_epoch);
            let mut end = SteerEvent::utterance_end(head, word_count, ev.revision + 1)
                .in_session(frame.session).in_utterance(frame.utterance);
            end.queued_epoch = Some(frame.speech_epoch);
            self.event = Some(end);
            self.hub.send(ev);
        }
        false
    }

    fn send_partial(&mut self, mut ev: SteerEvent, speech_epoch: u64) {
        ev.queued_epoch = Some(speech_epoch);
        // Seal a single-command partial even if its final transcript is filtered
        // out. An accepted final replaces this end, and Stop invalidates its epoch.
        if ev.signal == SteerSignal::DirectLocal && ev.word_count == 1
            && crate::steerer::unspaced_chinese_form(&ev.text, false)
        {
            let mut end = SteerEvent::utterance_end(&ev.text, 1, ev.revision + 1);
            end.session = ev.session;
            end.utterance = ev.utterance;
            end.queued_epoch = ev.queued_epoch;
            self.event = Some(end);
        }
        self.hub.send(ev);
    }

    fn send_final(&mut self, mut ev: SteerEvent, speech_epoch: u64) {
        self.event = None;
        if speech_epoch == self.hub.cancel_epoch() {
            ev.queued_epoch = Some(speech_epoch);
            self.hub.send(ev);
        }
    }

    // On mute, disconnect or a filtered final, seal only the accepted clause.
    fn finish(&mut self) {
        if let Some(end) = self.event.take()
            && end.queued_epoch == Some(self.hub.cancel_epoch())
        {
            self.hub.send(end);
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for PartialCapture<'_> {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(target_os = "linux")]
#[test]
fn idle_microphone_shows_the_request_then_dispatches_one_navigation() {
    let hub = SteeringHub::new().with_early_navigation(|head| head == "open youtube");
    let mut rx = hub.subscribe();
    let ui = RwLock::new(VoiceUiState::default());
    let mut steerer = IncrementalWordSteerer::new(3);
    let mut partials = PartialCapture { hub: &hub, event: None, prepared: false };
    let frame = PartialFrame {
        blocked: false, user_activated: true, active_at_onset: false,
        speech_epoch: hub.cancel_epoch(), session: 31, utterance: 32, session_samples_16k: 8000,
        utterance_onset_ms: Some(20), last_voiced_ms: Some(500),
    };
    let first = "Open YouTube";
    let boundary = "Open YouTube and";
    let request = "Open YouTube and search for cats";
    assert!(!hub.task_active());
    assert!(!partials.on_partial(&ui, &mut steerer, "", first, frame));
    assert_eq!(ui.read().partial_transcript, first);
    let prep = rx.try_recv().unwrap();
    assert_eq!(prep.signal, SteerSignal::PrepareSession);
    assert!(prep.text.is_empty() && rx.try_recv().is_err());
    assert!(!partials.on_partial(&ui, &mut steerer, first, boundary, frame));
    assert_eq!(ui.read().partial_transcript, boundary);
    let nav = rx.try_recv().unwrap();
    assert_eq!(nav.signal, SteerSignal::DirectLocal);
    assert_eq!(nav.text, "open youtube");
    assert!(!nav.is_final);
    hub.set_task_active(true);
    assert!(!partials.on_partial(&ui, &mut steerer, boundary, request, frame));
    assert_eq!(ui.read().partial_transcript, request);
    assert!(rx.try_recv().is_err());
    let fin = steerer.finalize_utterance(request).unwrap();
    assert_eq!(fin.delta.as_deref(), Some("and search for cats"));
    partials.send_final(final_event(fin).in_session(frame.session).in_utterance(frame.utterance), frame.speech_epoch);
    partials.finish();
    let end = rx.try_recv().unwrap();
    assert!(end.extends(&nav) && end.is_final && end.revision > nav.revision);
    assert_eq!(end.signal, SteerSignal::Speech);
    assert!(rx.try_recv().is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn unspaced_chinese_seals_only_the_accepted_clause_once() {
    for action in ["filter", "final", "cancel"] {
        let hub = SteeringHub::new();
        let mut rx = hub.subscribe();
        let mut partials = PartialCapture { hub: &hub, event: None, prepared: false };
        let text = "打開計算機。";
        let partial = SteerEvent::voice_partial(text, text, 1)
            .in_session(3).in_utterance(8).with_signal(SteerSignal::DirectLocal);
        partials.send_partial(partial, hub.cancel_epoch());
        let start = rx.try_recv().unwrap();
        assert_eq!(start.signal, SteerSignal::DirectLocal);
        match action {
            "filter" => assert!(!crate::audience::accept_final("打開計算機的說明。", true)),
            "final" => partials.send_final(
                SteerEvent::utterance_end(text, 1, 2).in_session(3).in_utterance(8), hub.cancel_epoch()),
            _ => { hub.request_cancel(); }
        }
        partials.finish();
        drop(partials);
        let end = rx.try_recv().unwrap();
        if action == "cancel" {
            assert_eq!(end.signal, SteerSignal::Stop);
        } else {
            assert_eq!(end.signal, SteerSignal::UtteranceEnd);
            assert_eq!((end.session, end.utterance, end.revision), (Some(3), Some(8), 2));
            assert_eq!(end.text, text);
        }
        assert!(rx.try_recv().is_err());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn unspaced_chinese_actions_require_an_active_unblocked_mic_path() {
    let hub = SteeringHub::new();
    let ui = RwLock::new(VoiceUiState::default());
    let mut steerer = IncrementalWordSteerer::new(3);
    let mut partials = PartialCapture { hub: &hub, event: None, prepared: false };
    let frame = PartialFrame {
        blocked: false, user_activated: true, active_at_onset: false,
        speech_epoch: hub.cancel_epoch(), session: 31, utterance: 32, session_samples_16k: 8000,
        utterance_onset_ms: None, last_voiced_ms: None,
    };
    let text = "打开计算器。";
    assert!(!partials.on_partial(&ui, &mut steerer, "", text, frame));
    hub.set_task_active(true);
    assert!(!partials.on_partial(&ui, &mut steerer, "", text, PartialFrame { blocked: true, ..frame }));
    assert!(!partials.on_partial(&ui, &mut steerer, "", "他说打开计算器。", frame));
    assert!(ui.read().partial_transcript.is_empty());
    assert!(!partials.on_partial(&ui, &mut steerer, "", "打开计算器", frame));
    assert!(partials.on_partial(&ui, &mut steerer, "打开计算器", text, frame));
    assert_eq!(ui.read().partial_transcript, text);
    let (SteerDecision::EmitPartial { full, .. }, _) = steerer.on_partial_adaptive(text, true) else {
        panic!("expected a complete command");
    };
    assert!(crate::audience::can_steer_early(&full, true));
    assert!(crate::audience::accept_final(text, true));
    for aside in ["開啟GitHub？", "“打開計算機”", "打開GitHub桌面版。"] {
        assert!(!crate::audience::accept_final(aside, true), "{aside}");
    }
    let end = final_event(steerer.finalize_utterance(text).unwrap());
    assert_eq!(end.signal, SteerSignal::UtteranceEnd);
    assert!(!end.text_changed);
}

#[cfg(target_os = "linux")]
#[test]
fn idle_navigation_requires_a_manual_mic_and_accepted_speech() {
    let hub = SteeringHub::new().with_early_navigation(|_| true);
    let mut rx = hub.subscribe();
    let ui = RwLock::new(VoiceUiState::default());
    let mut steerer = IncrementalWordSteerer::new(3);
    let mut partials = PartialCapture { hub: &hub, event: None, prepared: false };
    let frame = PartialFrame {
        blocked: false, user_activated: true, active_at_onset: false,
        speech_epoch: hub.cancel_epoch(), session: 31, utterance: 32, session_samples_16k: 8000,
        utterance_onset_ms: None, last_voiced_ms: None,
    };
    let aside = "I told him to open YouTube";
    for active in [true, false] {
        hub.set_task_active(active);
        assert!(!partials.on_partial(&ui, &mut steerer, "I told him", aside, frame));
        assert!(ui.read().partial_transcript.is_empty());
        assert!(!crate::audience::accept_final(aside, active));
        assert!(rx.try_recv().is_err());
    }
    let first = "Open YouTube";
    let next = "Open YouTube and";
    assert!(!partials.on_partial(&ui, &mut steerer, first, next, PartialFrame { blocked: true, ..frame }));
    assert!(ui.read().partial_transcript.is_empty() && rx.try_recv().is_err());
    assert!(!partials.on_partial(&ui, &mut steerer, first, next, PartialFrame { user_activated: false, ..frame }));
    assert_eq!(rx.try_recv().unwrap().signal, SteerSignal::PrepareSession);
    assert!(ui.read().partial_transcript.is_empty() && rx.try_recv().is_err());
    assert!(!partials.on_partial(&ui, &mut steerer, "", "Delete the file", frame));
    assert_eq!(ui.read().partial_transcript, "Delete the file");
    assert!(!steerer.has_started() && rx.try_recv().is_err());
    hub.request_cancel();
    assert_eq!(rx.try_recv().unwrap().signal, SteerSignal::Stop);
    assert!(!partials.on_partial(&ui, &mut steerer, first, next, frame));
    assert!(ui.read().partial_transcript.is_empty() && rx.try_recv().is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn interrupted_navigation_seals_the_clause_once_unless_stopped() {
    let hub = SteeringHub::new();
    let mut rx = hub.subscribe();
    let pending = || {
        let mut event = SteerEvent::utterance_end("go to workspace two", 4, 2);
        event.queued_epoch = Some(hub.cancel_epoch());
        PartialCapture { hub: &hub, event: Some(event), prepared: false }
    };
    let mut end = pending();
    end.finish();
    drop(end);
    assert_eq!(rx.try_recv().unwrap().signal, SteerSignal::UtteranceEnd);
    assert!(rx.try_recv().is_err());
    let end = pending();
    hub.request_cancel();
    drop(end);
    assert_eq!(rx.try_recv().unwrap().signal, SteerSignal::Stop);
    assert!(rx.try_recv().is_err());
}

fn ends_with_stop(text: &str) -> bool {
    text.trim_end_matches(|c: char| !c.is_alphanumeric()).to_lowercase().ends_with("stop")
}

#[test]
fn only_a_bare_stop_waits_for_listening() {
    for text in ["Stop.", "Please stop", "Hey Dive, stop!"] { assert!(ends_with_stop(text), "{text}"); }
    for text in ["Stop everything.", "Cancel", "Stop now"] { assert!(!ends_with_stop(text), "{text}"); }
}

#[cfg(not(any(windows, target_os = "linux")))]
use self::is_cancel_command as is_immediate_stop;

#[cfg(any(windows, target_os = "linux"))]
fn is_immediate_stop(text: &str) -> bool {
    // A provisional "wait" or "never mind" can introduce a correction.
    // Cancelling the utterance here would discard everything after it.
    let clean = text.trim().trim_end_matches(['.', '!', '?', ',']).to_lowercase();
    !matches!(clean.as_str(), "wait" | "hold on" | "hold up" | "never mind" | "nevermind"
        | "cancel that" | "forget it" | "dont do that" | "don't do that")
        && is_cancel_command(text)
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn wait_for_a_possible_correction_but_stop_immediately() {
    assert!(!is_immediate_stop("Wait,"));
    assert!(!is_immediate_stop("Never mind."));
    for text in ["Stop", "Cancel!", "Skydive, stop!"] {
        assert!(is_immediate_stop(text), "{text}");
    }
    #[cfg(target_os = "linux")]
    for text in ["Stop nu", "Afbryd", "Hej Skydive, annuller"] {
        assert!(is_immediate_stop(text), "{text}");
    }
    assert!(!is_immediate_stop("Don't stop"));
    assert!(!is_immediate_stop("Han sagde stop"));
}

/// Only local, harmless controls can cross the standby or playback boundary.
/// In particular "stop" must never cancel a task because it was read aloud.
#[derive(Debug, PartialEq)]
enum MonitorAction {
    Ignore,
    Silence,
    Hide,
    Wake(String),
}

fn local_control(text: &str) -> Option<MonitorAction> {
    use buadive_core::AppCommand::{HideOutput, StopSpeaking};
    match buadive_core::app_command::parse(text)?.as_slice() {
        [StopSpeaking] => Some(MonitorAction::Silence),
        [HideOutput] => Some(MonitorAction::Hide),
        _ => None,
    }
}

fn monitor_action(text: &str, may_wake: bool, verified: impl FnOnce() -> bool) -> MonitorAction {
    match local_control(text) {
        Some(MonitorAction::Silence) => MonitorAction::Silence,
        Some(MonitorAction::Hide) => if verified() { MonitorAction::Hide } else { MonitorAction::Ignore },
        None if may_wake => crate::steerer::hey_dive(text)
            .filter(|_| verified()).map_or(MonitorAction::Ignore, MonitorAction::Wake),
        _ => MonitorAction::Ignore,
    }
}

#[test]
fn standby_allows_only_scoped_controls() {
    use MonitorAction::*;
    for text in ["Shush!", "Quiet.", "Please be quiet", "Shush, please."] {
        assert_eq!(monitor_action(text, false, || true), Silence);
    }
    assert_eq!(monitor_action("Hide the output", false, || true), Hide);
    assert_eq!(monitor_action("Hide the output", true, || false), Ignore);
    for text in ["stop", "stop listening", "open the app", "quiet mode", "hide output and stop listening"] {
        assert_eq!(monitor_action(text, true, || true), Ignore, "{text}");
    }
    assert_eq!(monitor_action("Hey, Dave.", true, || true), Wake(String::new()));
    assert_eq!(monitor_action("Hey, Dave.", false, || true), Ignore, "playback cannot wake");
    assert_eq!(monitor_action("Hey, Dave.", true, || false), Ignore, "speaker rejected");
    let request = "Hey Dive, what does this mean?";
    assert_eq!(monitor_action(request, false, || true), Ignore, "playback cannot wake");
    assert_eq!(monitor_action(request, true, || false), Ignore, "speaker rejected");
    assert_eq!(monitor_action("Hey Dive.", true, || true), Wake(String::new()));
    assert_eq!(monitor_action(request, true, || true), Wake("what does this mean?".into()));

    // Multilingual standby wakes respect playback suppression and speaker verification.
    for (heard, want) in [
        ("Эй, Дайв.", ""),
        ("Эй, Дайв, открой калькулятор", "открой калькулятор"),
        ("Привет, Дайв, покажи погоду", "покажи погоду"),
        ("Окей, Дайв, открой браузер", "открой браузер"),
        ("嗨 Dive，打开计算器", "打开计算器"),
        ("嗨Dive，打开计算器", "打开计算器"),
        ("你好 BUA Dive，帮我搜索天气", "帮我搜索天气"),
        ("Salut Dive, ouvre YouTube", "ouvre YouTube"),
        ("Hei Dive, deschide calculatorul", "deschide calculatorul"),
        ("Hai Dive, buka kalkulator", "buka kalkulator"),
        ("مرحبا دايف، افتح الحاسبة", "افتح الحاسبة"),
        ("Merhaba Dive, hesap makinesini aç", "hesap makinesini aç"),
    ] {
        assert_eq!(monitor_action(heard, false, || true), Ignore, "playback cannot wake: {heard}");
        assert_eq!(monitor_action(heard, true, || false), Ignore, "speaker rejected: {heard}");
        assert_eq!(monitor_action(heard, true, || true), Wake(want.into()), "{heard}");
    }
    // Side talk and bare names never wake standby.
    for aside in [
        "Дайв",
        "Дайв, открой калькулятор",
        "Мы говорили про дайв вчера",
        "我在看 Dive 的代码",
        "潜水很好玩",
        "Dive branch has twenty commits",
    ] {
        assert_eq!(monitor_action(aside, true, || true), Ignore, "{aside}");
    }
    // Russian local standby controls: Silence bypasses speaker check, Hide requires speaker verification.
    for text in ["Тихо.", "Замолчи!", "Перестань говорить", "Не говори."] {
        assert_eq!(monitor_action(text, false, || false), Silence, "{text}");
    }
    assert_eq!(monitor_action("Скрой ответ.", false, || true), Hide);
    assert_eq!(monitor_action("Убери ответ", true, || false), Ignore);
    for text in ["Перестань слушать", "Скрой вырез", "Не скрывай вырез", "Скрой ответ и перестань слушать"] {
        assert_eq!(monitor_action(text, true, || true), Ignore, "{text}");
    }
}

fn is_cancel_command(text: &str) -> bool {
    let clean: String = text
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .trim()
        .to_ascii_lowercase();
    // Translated Hold signals retain their existing steering semantics.
    #[cfg(target_os = "linux")]
    if matches!(clean.as_str(), "wait" | "hold on" | "hold up") {
        return true;
    }
    let clean = buadive_core::russian::command(&clean)
        .or_else(|| buadive_core::arabic::command(&clean))
        .or_else(|| buadive_core::bengali::command(text))
        .or_else(|| buadive_core::indonesian::command(text).map(Into::into))
        .or_else(|| buadive_core::romanian::command(text))
        .or_else(|| buadive_core::french::command(text))
        .or_else(|| buadive_core::turkish::command(text))
        .or_else(|| buadive_core::chinese::command(text))
        .unwrap_or(clean);
    let mut command = clean.as_str();
    let prefixes = ["okay ", "ok ", "hey ", "no ", "wait ", "please ", "just "].into_iter();
    #[cfg(any(windows, target_os = "linux"))]
    let prefixes = prefixes.chain(["skydive ", "sky dive ", "bua dive ", "buadive ", "dive ", "hej ", "nej "]);
    // "Hey Dave, stop" is "Hey Dive, stop" misheard.
    if let Some(rest) = command.strip_prefix("hey ").and_then(|rest| {
        crate::steerer::MISHEARD_DIVE_AS_A_NAME.iter().find_map(|name| rest.strip_prefix(name)?.strip_prefix(' '))
    }) {
        command = rest;
    }
    while let Some(rest) = prefixes.clone().find_map(|p| command.strip_prefix(p)) {
        command = rest.trim_start();
    }
    let command = command.strip_suffix(" please").unwrap_or(command);
    #[cfg(target_os = "linux")]
    if matches!(command, "never mind" | "nevermind" | "forget it" | "lets stop"
        | "cancel all" | "stop everything" | "stop doing that" | "stop right now"
        | "dont do that" | "dont do it" | "do not do that" | "dont click" | "dont send it"
        | "i said stop" | "afbryd" | "annuller" | "stop nu" | "stop lige" | "stop det" | "stop alt")
    {
        return true;
    }
    matches!(command, "stop" | "cancel" | "abort" | "stop now" | "cancel that" | "stop it" | "stop that" | "stop this"
        | "stop stop" | "stop stop stop" | "stop drawing" | "stop typing" | "stop clicking" | "cancel it" | "cancel this")
}

#[test]
fn natural_stop_phrases_cancel_but_other_uses_of_stop_do_not() {
    for text in ["Stop.", "Okay, stop.", "No, wait, stop it!", "Stop please", "stop drawing"] {
        assert!(is_cancel_command(text), "{text}");
    }
    #[cfg(any(windows, target_os = "linux"))]
    for text in ["Hey Dive, stop!", "Dive, cancel that.", "Hey Skydive, stop!"] {
        assert!(is_cancel_command(text), "{text}");
    }
    assert!(is_cancel_command("Hey Dave, stop!") && !is_cancel_command("Hey Dave, stop the music"));
    for text in ["Wait!", "Never mind.", "Don't do that", "Stop everything"] {
        assert_eq!(is_cancel_command(text), cfg!(target_os = "linux"), "{text}");
    }
    for text in ["Stop the music", "Don't stop", "Open the bus stop page", "Okay"] {
        assert!(!is_cancel_command(text), "{text}");
    }
}

#[test]
fn indonesian_stop_words_cancel_but_requests_that_contain_them_do_not() {
    for text in ["Berhenti.", "Berhenti, berhenti!", "Oke, stop dulu.", "Tolong hentikan", "Batal."] {
        assert!(is_cancel_command(text), "{text}");
    }
    for text in ["Jangan berhenti", "Jangan tutup jendela", "Batalkan", "Batalkan pesanan ini", "Berhenti berlangganan", "Tunggu"] {
        assert!(!is_cancel_command(text), "{text}");
    }
}

#[test]
fn french_stop_words_cancel_but_requests_that_contain_them_do_not() {
    for text in ["Arrête.", "Arrête, arrête !", "Bon, arrête-toi", "Arrête d'écrire", "Annuler"] {
        assert!(is_cancel_command(text), "{text}");
    }
    for text in ["Arrête la musique", "N'arrête pas", "Annule la commande", "D'accord", "Oui"] {
        assert!(!is_cancel_command(text), "{text}");
    }
}

#[test]
fn bengali_stop_words_cancel_but_requests_that_contain_them_do_not() {
    for text in ["থামো।", "থামো, থামো!", "ঠিক আছে, থামো", "বাতিল করো"] {
        assert!(is_cancel_command(text), "{text}");
    }
    assert_eq!(is_cancel_command("সব থামাও"), cfg!(target_os = "linux"));
    for text in ["ট্যাব বন্ধ করো", "সংগীত থামাও", "থামো না", "ঠিক আছে", "খোলো ইউটিউব"] {
        assert!(!is_cancel_command(text), "{text}");
    }
}

#[test]
fn chinese_stop_words_cancel_but_requests_that_contain_them_do_not() {
    for text in ["停止。", "停下来！", "好了，停一下", "别画了", "取消"] {
        assert!(is_cancel_command(text), "{text}");
    }
    for text in ["停止播放音乐", "不要停止", "取消这个订单", "好的", "是的"] {
        assert!(!is_cancel_command(text), "{text}");
    }
}

#[test]
fn romanian_stop_words_cancel_but_requests_that_contain_them_do_not() {
    for text in ["Oprește.", "Oprește-te!", "Opreste", "Gata, oprește-te, te rog.", "Ajunge!", "Anulare"] {
        assert!(is_cancel_command(text), "{text}");
    }
    for text in ["Nu te opri", "Oprește muzica", "Anulează", "Anulează comanda", "Așteaptă", "Nu închide fereastra"] {
        assert!(!is_cancel_command(text), "{text}");
    }
}

#[cfg(test)]
fn same_transcript(a: &str, b: &str) -> bool {
    let normalized = |s: &str| s.trim().trim_end_matches(['.', '?', '!', ',']).to_lowercase();
    normalized(a) == normalized(b)
}

#[test]
fn confirmation_and_stray_speech_do_not_redirect_a_command() {
    assert!(same_transcript("Like this video.", "like this video"));
    assert!(!same_transcript("play this video", "pause this video"));
    assert!(is_filler_noise("I."));
    assert!(is_filler_noise("Uh, can you"));
    assert!(is_filler_noise("And you know"));
    assert!(!is_filler_noise("Pause."));
    assert!(!is_filler_noise("Yo what does this mean?"));
    assert!(!is_filler_noise("What's this?"));
    assert!(is_filler_noise("Yo, uh, what..."));
    for text in ["Hey Dive.", "Hey, Dave."] { assert!(is_filler_noise(text), "{text}"); }
    for text in ["Hey Dive, pause", "Hey Dave, open YouTube", "Dave"] { assert!(!is_filler_noise(text), "{text}"); }
    assert!(!is_filler_noise("Open Google Docs"));
    assert!(is_filler_noise("Ну, эм"));
    assert!(!is_filler_noise("Да."));
    assert!(is_cancel_command("Стоп.") && is_cancel_command("Отмена."));
    // The start of "отмени последнее действие" must not cancel the run.
    assert!(!is_cancel_command("Отмени.") && !is_cancel_command("Отмени последнее действие"));
}

fn is_filler_noise(text: &str) -> bool {
    // "Hey Dive" on its own asks for the microphone, which is already on here. It is not a task.
    !crate::steerer::has_actionable_text(text) || crate::steerer::hey_dive(text).is_some_and(|request| request.is_empty())
}

/// Live diagnostic probe for `buadive test-mic`: opens default WASAPI input, records `duration_ms`,
/// resamples to 16 kHz, and reports device info, sample count, ambient/peak RMS, and Silero neural VAD probabilities.
pub fn probe_microphone(duration_ms: u64) -> Result<String> {
    let cfg = buadive_core::VoiceConfig::default();
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| anyhow!("no default microphone found"))?;
    let dev_name = device.name().unwrap_or_else(|_| "Default Mic".into());
    let (stream_cfg, sample_fmt) = open_default_input_config(&device)?;
    let (pcm_tx, pcm_rx) = mpsc::sync_channel::<Vec<f32>>(256);
    let stream = build_resampled_input_stream(&device, &stream_cfg, sample_fmt, pcm_tx)?;
    stream.play()?;

    let mut vad = VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), 512, 32);
    let mut acc = Vec::new();
    let mut total_samples = 0usize;
    let mut peak_rms = 0.0f32;
    let mut min_rms = f32::MAX;
    let mut peak_prob = 0.0f32;
    let mut voiced_frames = 0usize;
    let mut total_frames = 0usize;
    let started = Instant::now();
    let target = Duration::from_millis(duration_ms.max(300));

    while started.elapsed() < target {
        if let Ok(chunk) = pcm_rx.recv_timeout(Duration::from_millis(40)) {
            total_samples += chunk.len();
            acc.extend_from_slice(&chunk);
            while acc.len() >= 512 {
                let frame: Vec<f32> = acc.drain(..512).collect();
                let (voiced, rms, prob, _) = vad.process(&frame);
                peak_rms = peak_rms.max(rms);
                min_rms = min_rms.min(rms);
                peak_prob = peak_prob.max(prob);
                if voiced {
                    voiced_frames += 1;
                }
                total_frames += 1;
            }
        }
    }
    drop(stream);

    Ok(format!(
        "Device: {} | Native: {}Hz {}ch {:?} | VAD: {} | 16kHz samples: {} ({} frames) | min_rms={:.5} peak_rms={:.5} | peak_speech_prob={:.3} | voiced_frames={}/{}",
        dev_name,
        stream_cfg.sample_rate.0,
        stream_cfg.channels,
        sample_fmt,
        vad.label(),
        total_samples,
        total_frames,
        if min_rms == f32::MAX { 0.0 } else { min_rms },
        peak_rms,
        peak_prob,
        voiced_frames,
        total_frames
    ))
}

#[cfg(test)]
#[test]
fn every_finished_load_bumps_the_revision() {
    let broken = VoiceConfig {
        stt_model_path: "missing.gguf".into(),
        vad_model_path: "missing".into(),
        ..VoiceConfig::default()
    };
    let voice = VoiceEngine::start(broken.clone(), SteeringHub::new());
    let after = |loads| {
        for _ in 0..500 {
            let state = voice.ui_state();
            if state.revision >= loads {
                return state;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("load {loads} never finished");
    };
    assert!(after(1).last_error.is_some());
    // A reload that fails the same way again must still be visible (#97).
    voice.reload(broken.clone());
    assert!(after(2).last_error.is_some());
    voice.reload(VoiceConfig { enabled: false, ..broken });
    let disabled = after(3);
    assert!(!disabled.ready && disabled.last_error.is_none());
    assert_eq!(disabled.backend_label, "Voice disabled in settings");
    voice.shutdown();
}
