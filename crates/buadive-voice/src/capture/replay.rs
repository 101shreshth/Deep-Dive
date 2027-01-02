//! Exercise the production mic loop using local synthetic audio, without touching the desktop.
use super::*;
use buadive_core::{AppCommand, SteerSource, VoiceFeedbackMode};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

/// The default speech model, or the one in BUADIVE_STT_TEST_MODEL.
fn voice() -> VoiceConfig {
    let mut cfg = VoiceConfig::default();
    if let Ok(model) = std::env::var("BUADIVE_STT_TEST_MODEL") {
        cfg.cohere_english = model.to_lowercase().contains("cohere");
        cfg.stt_model_path = model;
    }
    cfg
}

fn audio(phrase: &str) -> Result<Vec<f32>> {
    let Some(dir) = std::env::var_os("BUADIVE_PIPER_TEST_DIR").map(std::path::PathBuf::from) else {
        return windows_voice(phrase);
    };
    let mut child = Command::new(dir.join("piper/piper.exe"))
        .args(["--model", "en_US-lessac-low.onnx", "--output_raw"])
        .args(["--noise_scale", "0", "--noise_w", "0"])
        .current_dir(dir)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    writeln!(child.stdin.take().unwrap(), "{phrase}")?;
    let output = child.wait_with_output()?;
    anyhow::ensure!(output.status.success() && output.stdout.len() > 1024);
    let mut samples = vec![0.; 4096];
    samples.extend(
        output
            .stdout
            .chunks_exact(2)
            .map(|p| f32::from(i16::from_le_bytes([p[0], p[1]])) / 32768.),
    );
    samples.resize(samples.len() + 24000, 0.);
    Ok(samples)
}

/// Speech from the voice that comes with Windows, as 16 kHz samples. Nothing is played.
fn windows_voice(phrase: &str) -> Result<Vec<f32>> {
    let script = "Add-Type -AssemblyName System.Speech; $v = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
        $m = New-Object System.IO.MemoryStream; $f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, 'Sixteen', 'Mono'); \
        $v.SetOutputToAudioStream($m, $f); $v.Speak($env:PHRASE); [Convert]::ToBase64String($m.ToArray())";
    let output = Command::new("powershell.exe").args(["-NoProfile", "-Command", script])
        .env("PHRASE", phrase).creation_flags(0x08000000).output()?;
    let text = String::from_utf8(output.stdout)?;
    let bits = text.trim().trim_end_matches('=').bytes().map(|c| match c {
        b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, _ => 63,
    }).collect::<Vec<_>>();
    let bytes = bits.chunks(4).flat_map(|c| {
        let n = c.iter().fold(0u32, |n, &b| n << 6 | u32::from(b)) << (6 * (4 - c.len()));
        n.to_be_bytes()[1..c.len()].to_vec()
    }).collect::<Vec<_>>();
    anyhow::ensure!(bytes.len() > 1024, "Windows has no speech voice: {}", String::from_utf8_lossy(&output.stderr));
    let mut samples = vec![0.; 4096];
    samples.extend(bytes.chunks_exact(2).map(|p| f32::from(i16::from_le_bytes([p[0], p[1]])) / 32768.));
    samples.resize(samples.len() + 24000, 0.);
    add_room_noise(&mut samples);
    Ok(samples)
}

/// A real microphone is never fully silent. The speech model hears "Okay." in digital silence.
fn add_room_noise(samples: &mut [f32]) {
    let mut seed = 1u32;
    for sample in samples {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        *sample += (seed as f32 / u32::MAX as f32 - 0.5) * 0.002;
    }
}

/// Speaks `phrase` in real time to the production loop. `react` sees each event and the engine.
/// Returns what was sent, and how long the loop ran after it was told to stop.
fn speak(
    stt: &mut TranscribeEngine, vad: &mut VadEngine, hub: &SteeringHub, phrase: &str,
    react: impl Fn(&SteerEvent, &VoiceEngine) -> bool + Send,
) -> Result<(Vec<SteerEvent>, Option<Duration>)> {
    let pcm = audio(phrase)?;
    let (engine, commands) = engine_without_a_worker(hub.clone());
    let mut events = hub.subscribe();
    let (tx, rx) = mpsc::channel();
    let done = AtomicBool::new(false);
    stt.reset();
    vad.reset();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let begin = Instant::now();
            for (i, block) in pcm.chunks(512).enumerate() {
                std::thread::sleep((begin + Duration::from_millis(32 * i as u64)).saturating_duration_since(Instant::now()));
                if tx.send(block.to_vec()).is_err() { break; }
            }
        });
        let (watched, done) = (engine.clone(), &done);
        let heard = scope.spawn(move || {
            let (mut heard, mut stopped) = (Vec::new(), None);
            loop {
                let finished = done.load(Ordering::SeqCst);
                while let Ok(event) = events.try_recv() {
                    if stopped.is_none() && react(&event, &watched) { stopped = Some(Instant::now()); }
                    heard.push(event);
                }
                if finished { return (heard, stopped); }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let exit = run_continuous_listening(
            stt, &mut IncrementalWordSteerer::new(3), vad, hub, &engine.ui_state, &engine.listening_flag,
            &engine.mute, &engine.confirm_intercept, &engine.confirm_transcript, &commands, &mut None, false, &rx,
            false, &engine.corrector, &mut SpeakerVerifier::new(false, 0.7, None), &engine.speech_guard,
        );
        let ended = Instant::now();
        drop(rx);
        done.store(true, Ordering::SeqCst);
        let (heard, stopped) = heard.join().unwrap();
        exit?;
        Ok((heard, stopped.map(|at| ended.saturating_duration_since(at))))
    })
}

#[test]
#[ignore = "Requires installed local STT. No mic, speakers or network."]
fn muting_mid_sentence_loopback() -> Result<()> {
    let cfg = voice();
    let mut stt = TranscribeEngine::load_for_voice(&cfg)?;
    let mut vad = VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), cfg.vad_silence_ms, 32);
    let phrase = "Open the settings page and then change the background colour to dark blue.";
    for round in 0..3 {
        // Left alone, the sentence arrives in parts and then ends.
        let hub = SteeringHub::new();
        let (heard, _) = speak(&mut stt, &mut vad, &hub, phrase, |_, _| false)?;
        assert!(heard.iter().any(|e| e.source == SteerSource::VoicePartial) && heard.last().unwrap().is_final);
        assert!(!heard.iter().any(|e| hub.is_withdrawn(e)));

        // Muted after its first words, all of it is taken back and nothing else changes.
        let hub = SteeringHub::new();
        let before = (hub.cancel_epoch(), hub.intent_generation());
        let (heard, stopped) = speak(&mut stt, &mut vad, &hub, phrase, |event, engine| {
            event.source == SteerSource::VoicePartial && { engine.mute(); true }
        })?;
        println!("[MUTE] round {round}: heard {:?}, capture ended {:?} after the click",
            heard.iter().map(|e| &e.text).collect::<Vec<_>>(), stopped.unwrap());
        assert!(!heard.is_empty() && heard.iter().all(|e| !e.is_final));
        assert!(heard.iter().filter(|e| e.source == SteerSource::VoicePartial).all(|e| hub.is_withdrawn(e)));
        assert_eq!(before, (hub.cancel_epoch(), hub.intent_generation()));
        assert!(!hub.is_cancelled() && !hub.is_paused());
        assert!(stopped.unwrap() < Duration::from_millis(400), "{stopped:?}");
    }
    Ok(())
}

#[test]
#[ignore = "Requires installed local STT. No mic, speakers or network."]
fn releasing_the_shortcut_mid_sentence_loopback() -> Result<()> {
    let cfg = voice();
    let mut stt = TranscribeEngine::load_for_voice(&cfg)?;
    let mut vad = VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), cfg.vad_silence_ms, 32);
    let hub = SteeringHub::new();
    let (heard, _) = speak(&mut stt, &mut vad, &hub, "Open the settings page and then close it.", |event, engine| {
        event.source == SteerSource::VoicePartial && { engine.finish_listening(); true }
    })?;
    println!("[RELEASE] {:?}", heard.iter().map(|e| (&e.text, e.is_final)).collect::<Vec<_>>());
    assert!(heard.last().unwrap().is_final, "the words said before the release are still a command");
    assert!(!heard.iter().any(|e| hub.is_withdrawn(e)));
    Ok(())
}

#[test]
#[ignore = "Requires installed local STT. No mic, speakers or network."]
fn saying_stop_listening_keeps_the_task_loopback() -> Result<()> {
    let cfg = voice();
    let mut stt = TranscribeEngine::load_for_voice(&cfg)?;
    let mut vad = VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), cfg.vad_silence_ms, 32);
    let mut cancelled = Vec::new();
    for phrase in ["Stop listening.", "Please stop listening.", "You can stop listening now.", "Stop.", "Stop everything.",
        "Wait, make it shorter.", "Never mind, use the other window."] {
        let hub = SteeringHub::new();
        let mut commands = hub.subscribe_app_commands();
        let (begin, at) = (Instant::now(), parking_lot::Mutex::new(None));
        let watch = hub.clone();
        let (heard, _) = std::thread::scope(|scope| {
            let (at, done) = (&at, Arc::new(AtomicBool::new(false)));
            let stop = Arc::clone(&done);
            scope.spawn(move || while !stop.load(Ordering::SeqCst) {
                if watch.is_cancelled() && at.lock().is_none() { *at.lock() = Some(begin.elapsed()); }
                std::thread::sleep(Duration::from_millis(2));
            });
            let spoken = speak(&mut stt, &mut vad, &hub, phrase, |_, _| false);
            done.store(true, Ordering::SeqCst);
            spoken
        })?;
        println!("[STOP] {phrase:?}: cancelled at {:?}, heard {:?}, command {:?}", at.lock(),
            heard.iter().map(|e| &e.text).collect::<Vec<_>>(), commands.try_recv().ok());
        cancelled.push(at.lock().is_some());
    }
    assert_eq!(cancelled, [false, false, false, true, true, false, false]);
    Ok(())
}

/// Prints what the speech model makes of each 16 kHz mono WAV in BUADIVE_WAKE_WAV_DIR, and whether it would wake.
#[test]
#[ignore = "Requires installed local STT and a folder of recordings. No mic, speakers or network."]
fn wake_phrase_survey() -> Result<()> {
    let mut stt = TranscribeEngine::load_for_voice(&voice())?;
    let mut files = std::fs::read_dir(std::env::var("BUADIVE_WAKE_WAV_DIR")?)?
        .map(|entry| Ok(entry?.path())).collect::<Result<Vec<_>>>()?;
    files.sort();
    for file in files.iter().filter(|f| f.extension().is_some_and(|e| e == "wav")) {
        let bytes = std::fs::read(file)?;
        let data = bytes.windows(4).position(|w| w == b"data").map_or(44, |at| at + 8);
        let mut pcm = vec![0.; 4096];
        pcm.extend(bytes[data..].chunks_exact(2).map(|p| f32::from(i16::from_le_bytes([p[0], p[1]])) / 32768.));
        pcm.resize(pcm.len() + 24000, 0.);
        add_room_noise(&mut pcm);
        stt.reset();
        for block in pcm.chunks_exact(512) { let _ = stt.feed_voiced(block, true); }
        let heard = stt.finalize()?;
        println!("[WAKE] {}\t{}\t{}", file.file_stem().unwrap().to_string_lossy(),
            crate::steerer::hey_dive(&heard).is_some(), heard.trim());
    }
    Ok(())
}

/// Opens the microphone for a moment. The sound is counted and thrown away.
#[test]
#[ignore = "Opens the microphone. Measures how long unmuting takes."]
fn measure_unmute() -> Result<()> {
    let first_sound = |rx: &mpsc::Receiver<Vec<f32>>| rx.recv_timeout(Duration::from_secs(3)).map(drop);
    let ms = |at: Instant| at.elapsed().as_secs_f64() * 1000.;
    let mut rows = Vec::new();
    for raw in [true, false] {
        for _ in 0..6 {
            let begin = Instant::now();
            let device = select_input_device(None)?;
            let name = device.name()?;
            let found = ms(begin);
            let (mic, rx) = start_plain_mic(&device, &name, raw)?;
            let opened = ms(begin);
            first_sound(&rx)?;
            let sound = ms(begin);
            let begin = Instant::now();
            drop(mic);
            rows.push((raw, found, opened, sound, ms(begin)));
        }
    }
    for (raw, found, opened, sound, closed) in &rows {
        println!("[UNMUTE] raw={raw} found {found:.0} ms, opened {opened:.0} ms, first sound {sound:.0} ms, closed in {closed:.0} ms");
    }
    // The alternative: keep a stopped stream and start it again.
    let device = select_input_device(None)?;
    let (stream_cfg, format) = open_default_input_config(&device)?;
    let (tx, rx) = mpsc::sync_channel(1024);
    let stream = build_resampled_input_stream(&device, &stream_cfg, format, tx)?;
    for _ in 0..6 {
        let begin = Instant::now();
        stream.play()?;
        first_sound(&rx)?;
        println!("[UNMUTE] kept stream: first sound {:.0} ms", ms(begin));
        stream.pause()?;
        std::thread::sleep(Duration::from_millis(300));
        while rx.try_recv().is_ok() {}
    }
    Ok(())
}

/// What the first unmute costs after the idle timer has freed the speech model.
#[test]
#[ignore = "Requires installed local STT. Measures loading it."]
fn measure_speech_model_load() -> Result<()> {
    let cfg = voice();
    for _ in 0..4 {
        let begin = Instant::now();
        let mut stt = TranscribeEngine::load_for_voice(&cfg)?;
        let loaded = begin.elapsed();
        let _ = stt.feed_voiced(&[0.; 512], true);
        println!("[MODEL] {} on {}: loaded {loaded:?}, first frame {:?}", stt.model_label(), stt.engine(), begin.elapsed());
    }
    Ok(())
}

#[test]
#[ignore = "Requires installed local STT. Uses Piper from BUADIVE_PIPER_TEST_DIR or a Windows voice. No mic, speakers or network."]
fn spoken_controls_loopback() -> Result<()> {
    let cfg = voice();
    let mut stt = TranscribeEngine::load_for_voice(&cfg)?;
    let mut vad =
        VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), cfg.vad_silence_ms, 32);
    for (phrase, playback, silence, wake, dismiss, task) in [
        ("Hey Dive!", false, false, true, false, false),
        (
            "Hey Dive, what does this mean?",
            false,
            false,
            true,
            false,
            true,
        ),
        ("Open the app.", false, false, false, false, false),
        ("Hide the output.", false, false, false, true, false),
        ("Quiet.", true, true, false, false, false),
        ("Shush!", true, true, false, false, false),
        ("Josh.", true, false, false, false, false),
        (
            "Hey Dive, what does this mean?",
            true,
            false,
            false,
            false,
            false,
        ),
    ] {
        // The Windows voice doesn't hiss enough for this one to be heard as a shush.
        if phrase == "Shush!" && std::env::var_os("BUADIVE_PIPER_TEST_DIR").is_none() { continue; }
        let pcm = audio(phrase)?;
        let (tx, rx) = mpsc::channel();
        for block in pcm.chunks(512) {
            tx.send(block.to_vec())?;
        }
        drop(tx);
        let hub = SteeringHub::new();
        let mut events = hub.subscribe();
        let mut commands = hub.subscribe_app_commands();
        let active = Arc::new(AtomicBool::new(false));
        let ui = Arc::new(RwLock::new(VoiceUiState::default()));
        let feedback = SpeechFeedbackGuard::new(VoiceFeedbackMode::Conversational);
        if playback {
            feedback.begin_utterance("Example answer.", 2000);
        }
        stt.reset();
        vad.reset();
        run_continuous_listening(
            &mut stt,
            &mut IncrementalWordSteerer::new(3),
            &mut vad,
            &hub,
            &ui,
            &active,
            &MuteState::default(),
            &Arc::new(AtomicBool::new(false)),
            &Arc::new(RwLock::new(String::new())),
            &mpsc::channel().1,
            &mut None,
            true,
            &rx,
            false,
            &ContextSpeechCorrector::new(),
            &mut SpeakerVerifier::new(false, 0.7, None),
            &feedback,
        )?;
        println!("Tested {phrase:?} (playback={playback})");
        // A request ends the turn. "Hey Dive" on its own still waits for one.
        assert_eq!(active.load(Ordering::SeqCst), wake && !task, "{phrase}");
        assert_eq!(feedback.is_speaking(), playback && !silence, "{phrase}");
        assert_eq!(
            commands.try_recv().ok(),
            dismiss.then_some(AppCommand::HideOutput)
        );
        if wake {
            assert_eq!(events.try_recv()?.signal, SteerSignal::PrepareSession);
        }
        if task {
            let event = events.try_recv()?;
            assert!(event.is_user_intent() && event.is_final);
            assert!(
                event.text.to_lowercase().starts_with("what does this mean"),
                "{}",
                event.text
            );
        } else {
            assert!(ui.read().last_heard.is_empty());
        }
        assert!(events.try_recv().is_err() && commands.try_recv().is_err());
        assert!(!hub.is_cancelled());
    }
    Ok(())
}

/// "Filter other voices" shows the words first, so it has to say when it then ignores them.
#[test]
#[ignore = "Requires installed local STT. No mic, speakers or network."]
fn a_filtered_voice_is_reported_loopback() -> Result<()> {
    let cfg = voice();
    let mut stt = TranscribeEngine::load_for_voice(&cfg)?;
    let mut vad = VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), cfg.vad_silence_ms, 32);
    // The opposite of this voice, so that nothing it says can match.
    let mut verifier = SpeakerVerifier::new(true, 0.72, None);
    verifier.enroll_sample("Someone else", &audio("Hello, this is my voice.")?)?;
    let mut stranger = verifier.profile().unwrap().clone();
    stranger.embedding.iter_mut().for_each(|x| *x = -*x);
    let mut verifier = SpeakerVerifier::new(true, 0.72, Some(stranger));
    let ui = Arc::new(RwLock::new(VoiceUiState::default()));
    for (phrase, listening, turn_off, words) in [
        ("Open the settings page.", true, false, Some("open the settings page")),
        ("Hey Dive, what does this mean?", false, false, Some("")),
        ("Open the settings page.", true, true, None),
    ] {
        let hub = SteeringHub::new();
        let mut events = hub.subscribe();
        let active = Arc::new(AtomicBool::new(listening));
        let (sound, pcm) = mpsc::channel();
        for block in audio(phrase)?.chunks(512) { sound.send(block.to_vec())?; }
        drop(sound);
        let (send, commands) = mpsc::channel();
        if turn_off { send.send(VoiceCmd::AcceptEveryone)?; }
        stt.reset();
        vad.reset();
        run_continuous_listening(
            &mut stt, &mut IncrementalWordSteerer::new(3), &mut vad, &hub, &ui, &active, &MuteState::default(),
            &Arc::new(AtomicBool::new(false)), &Arc::new(RwLock::new(String::new())), &commands, &mut None, true, &pcm,
            false, &ContextSpeechCorrector::new(), &mut verifier, &SpeechFeedbackGuard::new(VoiceFeedbackMode::Silent),
        )?;
        let sent = std::iter::from_fn(|| events.try_recv().ok()).any(|e| e.is_user_intent());
        let state = ui.read().clone();
        println!("[FILTER] {phrase:?} listening={listening} filter off={turn_off}: sent {sent}, ignored {:?}", state.filtered);
        assert_eq!(sent, words.is_none(), "{phrase}");
        assert_eq!(state.filtered.map(|(_, t)| t.trim_end_matches('.').to_lowercase()).as_deref(), words, "{phrase}");
        assert_eq!(active.load(Ordering::SeqCst), listening, "an ignored voice never opens the microphone");
    }
    assert_eq!(ui.read().last_heard.trim_end_matches('.').to_lowercase(), "open the settings page");
    Ok(())
}

/// Plays sound in real time to a microphone that waits for "Hey Dive", while `hands` uses the shortcut.
/// Like the worker, it opens the microphone again whenever the loop returns, which takes about 20 ms.
fn with_shortcut(
    stt: &mut TranscribeEngine, vad: &mut VadEngine, pcm: Vec<f32>, hands: impl FnOnce(&VoiceEngine) + Send,
) -> Result<(Vec<String>, VoiceEngine)> {
    let hub = SteeringHub::new();
    let (engine, commands) = engine_without_a_worker(hub.clone());
    engine.listening_flag.store(false, Ordering::SeqCst);
    engine.mute.wake_word.store(true, Ordering::SeqCst);
    let mut events = hub.subscribe();
    let (tx, rx) = mpsc::channel();
    stt.reset();
    vad.reset();
    let over = AtomicBool::new(false);
    std::thread::scope(|scope| -> Result<()> {
        let begin = Instant::now();
        let over = &over;
        scope.spawn(move || {
            for (i, block) in pcm.chunks(160).enumerate() {
                std::thread::sleep((begin + Duration::from_millis(10 * i as u64)).saturating_duration_since(Instant::now()));
                let _ = tx.send(block.to_vec());
            }
            over.store(true, Ordering::SeqCst);
        });
        let person = engine.clone();
        scope.spawn(move || hands(&person));
        while !over.load(Ordering::SeqCst) {
            run_continuous_listening(
                stt, &mut IncrementalWordSteerer::new(3), vad, &hub, &engine.ui_state, &engine.listening_flag,
                &engine.mute, &engine.confirm_intercept, &engine.confirm_transcript, &commands, &mut None, true, &rx,
                false, &engine.corrector, &mut SpeakerVerifier::new(false, 0.7, None), &engine.speech_guard,
            )?;
            engine.mute.withdraw(&hub);
            stt.reset();
            std::thread::sleep(Duration::from_millis(20));
            while rx.try_recv().is_ok() {}
        }
        Ok(())
    })?;
    let mut heard = Vec::new();
    while let Ok(event) = events.try_recv() {
        if event.is_final { heard.push(event.text.to_lowercase()); }
    }
    Ok((heard, engine))
}

/// The words themselves, without the quiet around them.
fn words_of(phrase: &str) -> Result<Vec<f32>> {
    let pcm = audio(phrase)?;
    let loud = |s: &f32| s.abs() > 0.02;
    let (from, to) = (pcm.iter().position(loud).unwrap(), pcm.iter().rposition(loud).unwrap());
    Ok(pcm[from..=to].to_vec())
}

fn quiet(ms: usize) -> Vec<f32> {
    let mut pcm = vec![0.; ms * 16];
    add_room_noise(&mut pcm);
    pcm
}

fn wait_until(begin: Instant, ms: usize) {
    std::thread::sleep((begin + Duration::from_millis(ms as u64)).saturating_duration_since(Instant::now()));
}

/// Reports how often a held phrase arrives whole, pressing and releasing as tightly as people do.
#[test]
#[ignore = "Requires installed local STT. No mic, speakers or network."]
fn held_phrases_arrive_whole_loopback() -> Result<()> {
    let cfg = voice();
    let mut stt = TranscribeEngine::load_for_voice(&cfg)?;
    let mut vad = VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), cfg.vad_silence_ms, 32);
    let phrase = "Open the settings page and change the colour to purple.";
    let words = words_of(phrase)?;
    let long = words.len() / 16;
    let whole = |text: &String| text.starts_with("open the settings page") && text.trim_end_matches('.').ends_with("purple");
    let (mut good, mut all) = (0, 0);
    for (name, early) in [("as speaking starts", 0), ("a moment late", 120), ("a little late", 200)] {
        for round in 0..2 {
            let pcm = [quiet(700), words.clone(), quiet(2200)].concat();
            let begin = Instant::now();
            let (heard, engine) = with_shortcut(&mut stt, &mut vad, pcm, |person| {
                wait_until(begin, 700 + early);
                person.hold_to_talk();
                wait_until(begin, 700 + long + 20);
                person.finish_listening();
            })?;
            let ok = heard.len() == 1 && whole(&heard[0]) && !engine.is_listening();
            (good, all) = (good + usize::from(ok), all + 1);
            println!("[HOLD] pressed {name}, round {round}: {} {heard:?}", if ok { "whole" } else { "LOST" });
        }
    }
    // Pressed again while the first phrase is still being decoded.
    for gap in [60, 250] {
        let second = words_of("Close the blue window.")?;
        let pcm = [quiet(700), words.clone(), quiet(gap + 80), second.clone(), quiet(2200)].concat();
        let begin = Instant::now();
        let (heard, engine) = with_shortcut(&mut stt, &mut vad, pcm, |person| {
            wait_until(begin, 650);
            person.hold_to_talk();
            wait_until(begin, 700 + long + 20);
            person.finish_listening();
            wait_until(begin, 700 + long + gap);
            person.hold_to_talk();
            wait_until(begin, 700 + long + gap + 80 + second.len() / 16 + 20);
            person.finish_listening();
        })?;
        let said = heard.join(" ");
        let ok = said.starts_with("open the settings") && said.contains("purple") && said.contains("close the blue window") && !engine.is_listening();
        (good, all) = (good + usize::from(ok), all + 1);
        println!("[HOLD] pressed again after {gap} ms: {} {heard:?}", if ok { "whole" } else { "LOST" });
    }
    println!("[HOLD] {good} of {all} arrived whole");
    assert_eq!(good, all);
    Ok(())
}

#[test]
#[ignore = "Requires installed local STT. No mic, speakers or network."]
fn a_tap_listens_until_the_next_tap_loopback() -> Result<()> {
    let cfg = voice();
    let mut stt = TranscribeEngine::load_for_voice(&cfg)?;
    let mut vad = VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), cfg.vad_silence_ms, 32);
    let (one, two, three) = (words_of("Open the settings page.")?, words_of("Close the blue window.")?, words_of("Scroll to the bottom.")?);
    let second_tap = 500 + one.len() / 16 + 1600 + two.len() / 16 + 1500;
    let pcm = [quiet(500), one, quiet(1600), two, quiet(1900), three, quiet(1500)].concat();
    let begin = Instant::now();
    let (heard, engine) = with_shortcut(&mut stt, &mut vad, pcm, |person| {
        wait_until(begin, 300);
        assert!(!person.hold_to_talk());
        person.keep_listening();
        wait_until(begin, second_tap);
        assert!(person.hold_to_talk(), "the second tap finds the microphone open");
        person.finish_listening();
    })?;
    println!("[TAP] {heard:?}");
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert!(heard[0].starts_with("open the settings") && heard[1].contains("window"));
    assert!(!engine.is_listening() && !engine.is_muted() && engine.ui_state().monitoring);
    Ok(())
}

#[test]
#[ignore = "Requires installed local STT. No mic, speakers or network."]
fn hey_dive_listens_for_one_request_loopback() -> Result<()> {
    let cfg = voice();
    let mut stt = TranscribeEngine::load_for_voice(&cfg)?;
    let mut vad = VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), cfg.vad_silence_ms, 32);
    let say = |parts: &[(&str, usize)]| -> Result<Vec<f32>> {
        let mut pcm = quiet(500);
        for (phrase, after) in parts { pcm.extend(words_of(phrase)?); pcm.extend(quiet(*after)); }
        Ok(pcm)
    };
    for (name, parts, want) in [
        ("with a request", &[("Hey Dive, open the settings page.", 1600), ("Close the blue window.", 1600)][..], &["settings"][..]),
        ("on its own", &[("Hey Dive.", 1600), ("Open the settings page.", 1600), ("Close the blue window.", 1600)], &["settings"]),
        ("twice", &[("Hey Dive, open the settings page.", 1600), ("Hey Dive, close the blue window.", 1600)], &["settings", "window"]),
        ("and nothing more", &[("Hey Dive.", 11500), ("Close the blue window.", 1600)], &[]),
    ] {
        let (heard, engine) = with_shortcut(&mut stt, &mut vad, say(parts)?, |_| {})?;
        println!("[REQUEST] Hey Dive {name}: {heard:?}");
        assert_eq!(heard.len(), want.len(), "{name}: {heard:?}");
        assert!(heard.iter().zip(want).all(|(text, want)| text.contains(want)), "{name}: {heard:?}");
        assert!(!engine.is_listening() && engine.ui_state().monitoring, "{name}");
    }
    Ok(())
}

/// Left open by a tap. The first words belong to the tap, so the remarks come later.
#[test]
#[ignore = "Requires installed local STT. No mic, speakers or network."]
fn an_open_microphone_marks_what_may_be_for_others_loopback() -> Result<()> {
    let cfg = voice();
    let mut stt = TranscribeEngine::load_for_voice(&cfg)?;
    let mut vad = VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), cfg.vad_silence_ms, 32);
    for (phrase, active, sent, overheard) in [
        ("Open the settings page.", false, true, false),
        ("What is this?", false, true, true),
        ("Are we still meeting for dinner tonight?", false, true, true),
        ("Are we still meeting for dinner tonight?", true, false, false),
        ("He said open the door.", false, false, false),
    ] {
        let hub = SteeringHub::new();
        hub.set_task_active(active);
        let (heard, _) = speak(&mut stt, &mut vad, &hub, phrase, |_, _| false)?;
        let last = heard.iter().rev().find(|e| e.is_user_intent());
        println!("[OPEN] {phrase:?} during a task={active}: {:?}", last.map(|e| (&e.text, e.overheard)));
        assert_eq!(last.is_some(), sent, "{phrase}");
        assert!(last.is_none_or(|e| e.is_final && e.overheard == overheard && e.signal != SteerSignal::PrepareSession), "{phrase}");
    }
    Ok(())
}
