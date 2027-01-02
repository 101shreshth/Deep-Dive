use super::super::*;

pub(super) fn voice_settings(s: &CompanionState, k: &Kit, stack: bool, overlays: &mut Vec<El>) -> El {
    let lang = s.lang();
    let line = || if stack { col().w_full().gap(8.) } else { row().w_full().items_center().justify_between().gap(12.) };
    let label_column = || if stack { col().w_full() } else { col().grow(1.).shrink().min_w(0.) };
    let devices = std::iter::once(SelectOption::new("", tr(lang, "System default")))
        .chain(s.input_devices.iter().map(|name| SelectOption::new(name, name)));
    let current = s.cfg_snapshot.voice.input_device.as_deref().unwrap_or_default().trim();
    let microphone = Select::options("microphone-picker", devices)
        .current(Some(current)).placeholder(tr(lang, "Device unavailable")).label(tr(lang, "Input device"))
        .appearance(SelectAppearance::Field).fill().match_trigger_width().control_size(ControlSize::Large)
        .open_state(&s.microphone_picker, |s: &mut CompanionState| &mut s.microphone_picker)
        .on_choose(|s: &mut CompanionState, name, _| {
            s.select_microphone((!name.is_empty()).then(|| name.to_owned()));
        }).build(k, overlays);
    let meter_width = if stack { 60. } else { 136. };
    let listening = s.voice_ui.listening;
    let mic_status = tr(lang, if listening { "Listening" }
        else if s.voice_ui.muted || !s.voice_ui.monitoring { "Muted" }
        else if s.cfg_snapshot.voice.wake_on_hey_dive { "Wake standby" }
        else { "Voice controls" });
    let level = if listening { (s.voice_ui.rms_level * 1800.).clamp(0., meter_width) } else { 0. };
    let name = if s.voice_ui.mic_name.is_empty() { tr(lang, "Waiting for microphone…") } else { &s.voice_ui.mic_name };
    let input = section_card(tr(lang, "Microphone"), col().w_full().gap(14.)
        .child(row().w_full().gap(12.).items_center()
            .child(col().grow(1.).shrink().min_w(0.).child(microphone))
            .child(Button::new(tr(lang, "Refresh")).variant(ButtonVariant::GhostMuted)
                .on_press(|s: &mut CompanionState| s.refresh_microphones())
                .build(k).key("btn-refresh-mics")))
        .child(row().w_full().gap(10.).items_center()
            .child(IconButton::new(if s.voice_ui.muted { &ICON_MIC_OFF } else { &ICON_MIC }).side(32.)
                .label(if listening { "Mute microphone" } else { "Start listening" })
                .on_press(|s: &mut CompanionState| s.toggle_voice())
                .build(k).key("voice-settings-mic"))
            .child(pill_badge(mic_status,
                if listening { success_color() } else if s.voice_ui.muted { muted_color() } else { text_muted() }))
            .child(text(name.to_owned()).grow(1.).min_w(0.).shrink().truncate()
                .font(ui_style(lang, 13., 440.)).color(text_muted()))
            .child(row().w(meter_width).h(5.).fill(bg_hover())
                .child(el().w(level).h_full().fill(success_color()))))
            .children(cfg!(target_os = "macos").then(|| {
                row()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(10.0)
                    .child(
                        text(tr(lang, "Sound from this Mac is left out. To leave out other people and noise, start listening and choose Voice Isolation."))
                            .font(ui_style(lang, 12.0, 400.0).lh(15.0))
                            .color(text_muted()),
                    )
                    .child(
                        Button::new(tr(lang, "Voice Isolation"))
                            .variant(ButtonVariant::GhostMuted)
                            .control_size(ControlSize::Small)
                            .on_press(|_: &mut CompanionState| {
                                #[cfg(target_os = "macos")]
                                buadive_voice::show_microphone_modes();
                            })
                            .build(k)
                            .key("btn-mic-modes"),
                    )
            }))
    );
    let legacy_speech = Select::options(
        "legacy-speech-picker",
        SpeechModel::LEGACY
            .iter()
            .map(|m| SelectOption::new(m.file_name(), i18n::legacy_model_option(lang, *m))),
    )
    .label(tr(lang, "Legacy models"))
    .placeholder(tr(lang, "Legacy models (Moonshine Medium · Retired)"))
    .current(s.speech_model.is_legacy().then(|| s.speech_model.file_name()))
    .appearance(SelectAppearance::Field)
    .fill()
    .match_trigger_width()
    .control_size(ControlSize::Regular)
    .open_state(&s.legacy_speech_picker, |s: &mut CompanionState| {
        &mut s.legacy_speech_picker
    })
    .on_choose(|s: &mut CompanionState, file, _| {
        let picked = SpeechModel::from_path(file);
        s.choose_speech_model(picked);
    })
    .build(k, overlays);
    let v = &s.cfg_snapshot.voice;
    let english = s.speech_model == SpeechModel::Cohere2Nano && v.cohere_english && !v.cohere_vietnamese;
    let mixed = s.speech_model == SpeechModel::WhisperUrdu && v.whisper_hinglish;
    let advanced = s.show_all_speech || !(english || mixed);
    let voice_card = section_card("Speech recognition", col().w_full().gap(12.)
            .child(field_label("Speech is transcribed locally on this computer."))
            .child(row().w_full().gap(6.).flex_wrap()
                .child(Button::new("English only")
                    .variant(if english { ButtonVariant::Contrast } else { ButtonVariant::Neutral })
                    .on_press(|s: &mut CompanionState| s.choose_roman_voice(false))
                    .build(k).key("voice-english"))
                .child(Button::new("Roman Hinglish")
                    .variant(if mixed { ButtonVariant::Contrast } else { ButtonVariant::Neutral })
                    .on_press(|s: &mut CompanionState| s.choose_roman_voice(true))
                    .build(k).key("voice-hinglish"))
                .children((english || mixed).then(|| Button::new(if advanced { "Hide models" } else { "More models" })
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(|s: &mut CompanionState| s.show_all_speech = !s.show_all_speech)
                    .build(k).key("voice-more"))))
            .children(english.then(|| field_label("Cohere Transcribe 2 Nano · English recognition only.")))
            .children(mixed.then(|| field_label("Whisper Small · Experimental. Hindi and English in Roman letters only. Check mixed commands for mistakes.")))
            .children(advanced.then(|| super::super::welcome::speech_options(s, k, "seg-speech-model", stack)))
            .children(advanced.then_some(legacy_speech))
            .children((s.speech_model == SpeechModel::ParakeetUltra).then(|| {
                toggle_row(
                    "Romanian speech (Română)",
                    "Write what you say with Romanian letters. Turn off for languages other than Romanian and English.",
                    s.cfg_snapshot.voice.romanian_speech,
                    "sw-romanian-speech",
                    |s: &mut CompanionState| {
                        s.cfg_snapshot.voice.romanian_speech = !s.cfg_snapshot.voice.romanian_speech;
                        s.commit_config(true);
                        if let Some(ref deps) = s.deps {
                            deps.voice.reload(s.cfg_snapshot.voice.clone());
                        }
                    },
                    k,
                )
            }))
            .children((advanced && s.speech_model == SpeechModel::WhisperUrdu).then(|| {
                col().w_full().gap(7.)
                    .child(field_label("Spoken language"))
                    .child(SegmentedControl::new(&["Urdu", "Roman Hinglish"], Some(usize::from(s.cfg_snapshot.voice.whisper_hinglish)))
                        .key("seg-whisper-language").fit()
                        .on_pick(|s: &mut CompanionState, idx: usize, _| {
                            s.cfg_snapshot.voice.whisper_hinglish = idx == 1;
                            s.commit_config(true);
                            if let Some(d) = &s.deps { d.voice.reload(s.cfg_snapshot.voice.clone()); }
                        }).build(k))

            }))
            .children((advanced && matches!(s.speech_model, SpeechModel::Cohere2Nano | SpeechModel::Cohere2Q6 | SpeechModel::Cohere2Q8)).then(|| {
                let voice = &s.cfg_snapshot.voice;
                let language = if voice.cohere_vietnamese { 2 } else if voice.cohere_english { 1 } else { 0 };
                row().w_full().gap(8.).items_center().flex_wrap().justify_between()
                    .child(text("Spoken language").font(inter_style(14., 540.)).color(text_primary()))
                    .child(SegmentedControl::new(&["Auto", "English only", "Tiếng Việt"], Some(language))
                        .key("seg-cohere-language").fit()
                        .on_pick(|s: &mut CompanionState, idx: usize, _| {
                            s.cfg_snapshot.voice.cohere_english = idx == 1;
                            s.cfg_snapshot.voice.cohere_vietnamese = idx == 2;
                            s.commit_config(true);
                            if let Some(ref deps) = s.deps { deps.voice.reload(s.cfg_snapshot.voice.clone()); }
                        }).build(k))
            }))
            .child(toggle_row(
                "GPU acceleration",
                "Use the graphics card for transcription. The first command may take longer while it warms up.",
                s.cfg_snapshot.voice.use_vulkan,
                "sw-voice-vulkan",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.voice.use_vulkan = !s.cfg_snapshot.voice.use_vulkan;
                    s.commit_config(true);
                    if let Some(ref deps) = s.deps { deps.voice.reload(s.cfg_snapshot.voice.clone()); }
                }, k,
            ))
            .child(toggle_row(
                tr(lang, "Listen on startup"),
                tr(lang, "Opens the microphone when Deep Dive starts and keeps it open until you mute it or press Stop."),
                s.cfg_snapshot.voice.always_listening,
                "sw-always-listen",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.voice.always_listening = !s.cfg_snapshot.voice.always_listening;
                    if s.cfg_snapshot.voice.always_listening {
                        if s.cfg_snapshot.voice.wake_on_hey_dive {
                            s.cfg_snapshot.voice.wake_on_hey_dive = false;
                            if let Some(deps) = &s.deps {
                                deps.voice.reload(s.cfg_snapshot.voice.clone());
                            }
                        }
                        if let Some(ref deps) = s.deps {
                            deps.voice.unmute();
                        }
                    } else if let Some(ref deps) = s.deps {
                        deps.voice.stop_listening();
                    }
                    if let Some(ref deps) = s.deps {
                        s.voice_ui = deps.companion_voice();
                    }
                    s.commit_config(true);
                },
                k,
            ))
            .child(
                line()
                    .child(
                        label_column()
                            .gap(2.0)
                            .child(
                                text(tr(lang, "Unload speech model when idle"))
                                    .font(ui_style(lang, 13.0, 500.0).lh(16.0))
                                    .color(text_primary()),
                            )
                            .child(
                                text(tr(lang, "Free memory after a pause. Opening the microphone loads the model again. It stays loaded while waiting for “Hey Dive”."))
                                    .font(ui_style(lang, 11.5, 400.0).lh(15.0))
                                    .color(text_dim())
                                    .wrap(),
                            ),
                    )
                    .child({
                        const IDLE_SECS: [u64; 5] = [0, 60, 300, 900, 1800];
                        let idle_idx = IDLE_SECS
                            .iter()
                            .position(|&v| v == s.cfg_snapshot.voice.idle_unload_secs)
                            .unwrap_or(2);
                        SegmentedControl::new(&i18n::idle_unload_labels(lang), Some(idle_idx))
                            .key("seg-voice-idle-unload")
                            .fit()
                            .on_pick(|s: &mut CompanionState, idx: usize, _| {
                                s.cfg_snapshot.voice.idle_unload_secs = IDLE_SECS[idx];
                                s.commit_config(true);
                                if let Some(ref deps) = s.deps {
                                    deps.voice.reload(s.cfg_snapshot.voice.clone());
                                }
                            })
                            .build(k)
                    }),
            ),
    );

    #[cfg(target_os = "linux")]
    let voice_card = voice_card.child(toggle_row(
        tr(lang, "Filter side conversations with Jev"),
        tr(
            lang,
            if s.deps.is_some() && buadive_providers::jev::is_configured() {
                "When the intended listener is unclear, Deep Dive sends the final transcript to TypeSafe. Usage charges may apply. Manage the key under Providers."
            } else {
                "When the intended listener is unclear, Deep Dive sends the final transcript to TypeSafe. Usage charges may apply. Unavailable until you add a key under Providers or set TYPESAFE_API_KEY."
            },
        ),
        s.cfg_snapshot.jev_voice_filter,
        "sw-jev-voice-filter",
        |s: &mut CompanionState| {
            s.cfg_snapshot.jev_voice_filter = !s.cfg_snapshot.jev_voice_filter;
            s.commit_config(true);
        },
        k,
    ));
    let controls = col().w_full().gap(10.)
            .child(toggle_row(
                tr(lang, "Use my pointer for questions"),
                tr(lang, "Point at a control and ask “What does this mean?” Its position and accessible label help the model answer."),
                s.cfg_snapshot.pointer_context,
                "sw-pointer-context",
                |s: &mut CompanionState| {
                    s.cfg_snapshot.pointer_context = !s.cfg_snapshot.pointer_context;
                    s.commit_config(true);
                },
                k,
            ))
            .child(toggle_row(
                tr(lang, "Wake with “Hey Dive”"),
                tr(lang, "Keeps the mic and local speech model on in standby. Say “Hey Dive” alone or before each request. It waits for “Hey Dive” again afterwards."),
                s.cfg_snapshot.voice.wake_on_hey_dive,
                "sw-wake",
                |s: &mut CompanionState| {
                    let voice = &mut s.cfg_snapshot.voice;
                    voice.wake_on_hey_dive = !voice.wake_on_hey_dive;
                    if voice.wake_on_hey_dive { voice.always_listening = false; }
                    if let Some(deps) = &s.deps {
                        deps.voice.stop_listening();
                        deps.voice.reload(voice.clone());
                    }
                    s.commit_config(true);
                },
                k,
            ))
            .child(col().w_full().gap(6.)
                .child(text(tr(lang, "Your own names for Deep Dive")).font(ui_style(lang, 13.5, 500.)).color(text_primary()))
                .child(field_label(tr(lang, "Say one before a saved-task command, as in “Captain, run task Morning prep”. Separate names with commas. They stay in your settings on this PC.")))
                .child(TextInput::new(&s.names_edit).width(None)
                    .on_edit(|s: &mut CompanionState| &mut s.names_edit)
                    .on_submit(|s: &mut CompanionState, _| s.commit_config(true))
                    .label(tr(lang, "Your own names for Deep Dive"))
                    .build(k).key("spoken-names")));
    #[cfg(all(windows, target_arch = "x86_64"))]
    let controls = controls.child(spoken_replies(s, k, stack));
    #[cfg(target_os = "macos")]
    let voice_card = voice_card.child(toggle_row(
        tr(lang, "Speak actions and replies"),
        tr(lang, "Announces app launches and navigation, and reads replies in your Mac’s system voice."),
        s.cfg_snapshot.voice.feedback_mode != buadive_core::VoiceFeedbackMode::Silent,
        "sw-read-replies",
        |s| s.read_replies(s.cfg_snapshot.voice.feedback_mode == buadive_core::VoiceFeedbackMode::Silent),
        k,
    ));
    col().w_full().gap(16.).child(input)
        .child(section_card(tr(lang, "Voice and pointer"), controls)).child(voice_card)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn spoken_replies(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let lang = s.lang();
    let on = s.cfg_snapshot.voice.feedback_mode != buadive_core::VoiceFeedbackMode::Silent;
    if matches!(s.speech_pack, SpeechPack::Ready) {
        return toggle_row(
            tr(lang, "Read replies aloud"),
            tr(lang, "Piper · Lessac, English. While the mic is on, say “shush” or “quiet” to stop it."),
            on, "sw-read-replies", move |s| s.read_replies(!on), k,
        );
    }
    let mut line = if stack { col().w_full() } else { row().w_full().items_center().justify_between() };
    line = line.gap(14.).py(6.).child(col().min_w(0.).shrink().grow(1.).gap(4.)
        .child(text(tr(lang, "Read replies aloud")).font(ui_style(lang, 14., 510.)).color(text_primary()))
        .child(text(tr(lang, "Piper · Lessac, English · 86 MB. Runs locally. While the mic is on, say “shush” or “quiet” to stop it."))
            .w_full().wrap().font(ui_style(lang, 12.5, 420.).lh(18.)).color(text_dim())));
    match &s.speech_pack {
        SpeechPack::Installing(percent) => line.child(field_label(&i18n::installing_percent(lang, *percent))),
        status => {
            let failed = matches!(status, SpeechPack::Failed(_));
            let action = Button::new(tr(lang, if failed { "Retry" } else { "Install and enable" }))
                .variant(ButtonVariant::Contrast).control_size(ControlSize::Small)
                .on_press(|s: &mut CompanionState| s.install_speech_pack()).build(k).key("install-piper");
            let mut block = col().w_full().child(line.child(action));
            if let SpeechPack::Failed(message) = status {
                block = block.child(field_label(&i18n::could_not_install_voice(lang, message)));
            }
            block
        }
    }
}
