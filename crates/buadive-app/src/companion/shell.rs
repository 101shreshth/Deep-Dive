use super::*;

pub(super) fn build_custom_titlebar(s: &CompanionState, leading: f32, trailing: f32, over_sky: bool) -> El {
    let lang = s.lang();
    let ink = if over_sky { Color::srgb(0x12295A) } else { text_muted() };
    let hover = if over_sky { Color::WHITE.alpha(0.4) } else { bg_hover() };
    let win_btn = |key: &'static str, ic: &'static Icon, hover_bg: Color, label: &'static str| {
        row()
            .key(key)
            .w(42.0)
            .h(34.0)
            .center()
            .fill(Color::TRANSPARENT)
            .hover(hover_bg)
            .role("button")
            .label(tr(lang, label))
            .child(icon(ic, 12.5).color(ink))
    };

    let status_pill = if s.recording_hotkey {
        row()
            .px(8.0)
            .py(2.0)
            .fill(text_primary().alpha(0.14))
            .border(1.0, text_primary().alpha(0.55))
            .child(
                text(tr(lang, "Recording shortcut · Press keys (Esc to cancel)"))
                    .font(ui_style(lang, 10.5, 500.0).lh(13.0))
                    .color(text_primary()),
            )
    } else {
        el()
    };

    let kill_switch = if s.live_status.running || s.voice_ui.listening {
        row()
            .key("titlebar-kill-switch")
            .h(25.)
            .px(10.)
            .mr(8.0)
            .gap(5.0)
            .items_center()
            .fill(if over_sky { bg_void() } else { warning_color().alpha(0.12) })
            .hover(if over_sky { bg_elevated() } else { warning_color().alpha(0.22) })
            .role("button")
            .label(tr(lang, "Stop execution and mic"))
            .on_press(|s: &mut CompanionState| s.stop_active())
            .child(icon(&ICON_STOP, 11.).color(warning_color()))
            .child(
                text(tr(lang, "Stop"))
                    .font(ui_style(lang, 12., 560.).lh(15.))
                    .color(warning_color()),
            )
    } else {
        el()
    };

    let bar = row()
        .key("custom-titlebar")
        .pl(leading).pr(trailing)
        .w_full()
        .h(34.0)
        .fill(if over_sky { Color::TRANSPARENT } else { bg_void() })
        .items_center()
        .child(
            row()
                .grow(1.0)
                .h_full()
                .px(12.0)
                .gap(8.0)
                .items_center()
                .window_drag()
                .child(status_pill)
                .child(el().grow(1.0)),
        )
        .child(kill_switch);

    bar
        .child(
            win_btn("win-min", &ICON_WIN_MIN, hover, "Minimize")
                .on_press(|_: &mut CompanionState, tx: &mut Tx| tx.minimize()),
        )
        .child(
            win_btn("win-max", &ICON_WIN_MAX, hover, "Maximize")
                .on_press(|_: &mut CompanionState, tx: &mut Tx| tx.toggle_maximized()),
        )
        .child(
            win_btn("win-close", &ICON_WIN_CLOSE, Color::srgb(0xB91C1C), "Close")
                .on_press(|s: &mut CompanionState, tx: &mut Tx| {
                    // `close_window` skips the close-request hook, so check here as well.
                    if !s.hide_to_tray(crate::notch::tray_ready()) {
                        tx.close_window();
                    }
                }),
        )
}

pub(super) fn build_sidebar(s: &CompanionState, k: &Kit, blurred: bool, has_titlebar: bool) -> El {
    let lang = s.lang();
    let titlebar = has_titlebar.then(|| {
        row().key("sidebar-titlebar").w_full().h(34.).window_drag()
    });
    let brand = row().key("sidebar-brand").w_full().px(20.).gap(9.).items_center()
        .child(logo(34.))
        .child(pixel_heading(UiLanguage::English, "Deep Dive", 1., 120.))
        .child(text(APP_SHORT_VERSION).font(inter_style(12., 510.).lh(15.)).color(text_muted()));
    let brand = if has_titlebar {
        // Preserve the logo center and navigation position below the 34-point strip.
        brand.h(64.).pb(8.)
    } else {
        brand.h(72.).window_drag()
    };

    let model = row().key("sidebar-model").w_full().h(56.).px(11.).gap(8.)
        .items_center().hover(bg_hover()).role("button").label(tr(lang, "Change model"))
        .on_press(|s: &mut CompanionState| {
            s.menu_open = false;
            s.tab = ActiveTab::Models;
            s.settings_page = 0;
        })
        .child(col().grow(1.).shrink().min_w(0.).gap(3.)
            .child(text(sidebar_model_effort_label(s)).truncate()
                .font(ui_style(lang, 13.5, 550.).lh(17.)).color(text_primary()))
            .child(text(s.cfg_snapshot.provider.short_name()).truncate()
                .font(inter_style(12., 450.).lh(16.)).color(text_dim())))
        .child(icon(&ICON_NEXT, 14.).color(text_dim()));

    let nav_item = |en_label: &'static str, ic: &'static Icon, tab: ActiveTab, key: &'static str| {
        let label = tr(lang, en_label);
        let active = s.tab == tab;
        row()
            .key(key).role("button").label(label)
            .w_full().h(37.).px(12.).gap(10.).items_center()
            .fill(if active { accent().alpha(0.13) } else { Color::TRANSPARENT })
            .border_sides([0., 0., 0., 3.], if active { coral() } else { Color::TRANSPARENT })
            .hover(text_primary().alpha(0.11))
            .on_press(move |s: &mut CompanionState| {
                { s.menu_open = false; }
                if tab == ActiveTab::Tasks { s.open_tasks(); return; }
                if tab == ActiveTab::Benchmark { s.open_benchmark(); return; }
                if tab == ActiveTab::Timeline { s.fresh_session = false; }
                s.tab = tab;
            })
            .child(icon(ic, 17.0).color(if active { text_primary() } else { text_muted() }))
            .child(
                text(label)
                    .font(ui_style(lang, 14., if active { 560. } else { 450. }).lh(19.))
                    .color(if active { text_primary() } else { text_muted() }),
            )
    };

    let new_session = row().key("new-session-btn").role("button").label(tr(lang, "New session"))
        .w_full().h(37.).px(12.).gap(10.).items_center()
        .fill(Color::TRANSPARENT).hover(text_primary().alpha(0.11))
        .on_press(|s: &mut CompanionState| {
            s.menu_open = false;
            s.tab = ActiveTab::Timeline;
            if let Some(d) = &s.deps {
                d.new_session_signal.store(true, Ordering::SeqCst);
                // Dropped now too, so a relaunch before the next command does not bring it back.
                d.harness.forget_session();
            }
            s.fresh_session = true;
            s.details = false;
            s.toast = Some(tr(s.lang(), "Next command starts a new session. Saved memory stays available.").into());
        })
        .child(icon(&ICON_NEW, 17.).color(text_muted()))
        .child(text(tr(lang, "New session")).font(ui_style(lang, 14., 450.).lh(19.)).color(text_muted()));

    let nav = col()
        .w_full()
        .px(12.)
        .gap(3.)
        .child(new_session.mb(6.))
        .child(nav_item("Timeline", &ICON_TIMELINE, ActiveTab::Timeline, "nav-timeline"))
        .child(nav_item("Saved tasks", &tasks::BOOKMARK, ActiveTab::Tasks, "nav-tasks"))
        .child(nav_item("Benchmark", &benchmark::STOPWATCH, ActiveTab::Benchmark, "nav-benchmark"))
        .child(nav_item("Settings", &ICON_MODELS, ActiveTab::Models, "nav-models"));

    let mut runs_list = col().w_full().gap(4.);
    for run in s.runs.iter().rev().take(24) {
        let id = run.run_id.clone();
        let selected = !s.fresh_session && s.tab == ActiveTab::Timeline && s.selected_run_id.as_ref() == Some(&id);
        let count = run.command_count();
        let label = if count > 1 { i18n::commands_count(lang, count) } else { sidebar_model_name(s, &run.model) };
        let status = i18n::run_status(lang, run.success);
        let duration = run.total_ms.map(|ms| i18n::duration_secs_1(lang, ms))
            .unwrap_or_else(|| status.into());
        runs_list = runs_list.child(
            row().key(format!("run-{id}")).role("button").label(format!("{status} · {}", run.goal))
                .w_full().px(11.).py(10.).gap(10.)
                .fill(if selected { accent().alpha(0.10) } else { Color::TRANSPARENT })
                .hover(text_primary().alpha(0.10))
                .on_press(move |s: &mut CompanionState| {
                    s.menu_open = false;
                    s.fresh_session = false;
                    s.selected_run_id = Some(id.clone());
                    s.tab = ActiveTab::Timeline;
                })
                .child(el().size(6., 6.).mt(6.).fill(run_color(run.success)))
                .child(col().grow(1.).shrink().min_w(0.).gap(4.)
                    .child(text(run.goal.clone()).truncate().font(ui_style(lang, 13.5, 500.).lh(18.))
                        .color(if selected { text_primary() } else { text_muted() }))
                    .child(text(format!("{label}  ·  {duration}")).truncate()
                        .font(ui_style(lang, 12., 420.).lh(16.)).color(text_dim()))),
        );
    }

    let shortcut = if s.recording_hotkey {
        tr(lang, "Press keys…").to_string()
    } else {
        s.cfg_snapshot.hotkeys.toggle_notch.replace('+', " + ")
    };
    let (mic_action, mic_help, mic_icon, mic_color) = if s.voice_ui.listening {
        ("Mute", "Mute microphone. The current task keeps going.", &ICON_MIC, accent())
    } else if s.voice_ui.muted {
        ("Unmute", "Microphone muted. Start listening", &ICON_MIC_OFF, muted_color())
    } else {
        ("Voice", "Start listening", &ICON_MIC, text_muted())
    };
    let shortcut_button = row().key("footer-voice").w_full()
        .h(40.).pr(6.).gap(4.).items_center()
        .child(row().key("footer-mic").h(36.).grow(1.).gap(8.).px(9.)
            .items_center().hover(bg_hover()).role("button").label(mic_action)
            .help(mic_help)
            .on_press(|s: &mut CompanionState| s.toggle_voice())
            .child(icon(mic_icon, 17.).color(mic_color))
            .child(text(mic_action).font(inter_style(13., 500.)).color(if s.voice_ui.muted { mic_color } else { text_muted() })))
        .child(row().key("footer-hotkey-recorder").px(7.).py(6.).shrink().min_w(0.)
            .role("button").label("Change microphone shortcut").hover(bg_hover())
            .help("Record a new shortcut. Press Esc to cancel.")
            .on_press(|s: &mut CompanionState| s.start_recording_hotkey())
            .fill(text_primary().alpha(0.055)).border(1., text_primary().alpha(0.08))
            .child(text(shortcut).font(inter_style(11.5, 500.).lh(14.)).truncate()
                .color(if s.recording_hotkey { accent() } else { text_muted() })));

    let ultra_button = ultra_shortcut(s, k, "sidebar-ultra-fast").w_full();

    let feedback_button = row().key("sidebar-feedback").w_full()
        .h(36.).px(10.).gap(9.).items_center().hover(bg_hover())
        .role("button").label(tr(lang, "Feedback / Complaints"))
        .help(tr(lang, "Open the Deep Dive GitHub issues page in your default browser."))
        .on_press(|s: &mut CompanionState| {
            let lang = s.lang();
            s.menu_open = false;
            if s.deps.is_some() {
                if let Err(err) = buadive_cursor::AppCatalog::open_url(FEEDBACK_FORM_URL) {
                    s.toast = Some(i18n::couldnt_open_feedback(lang, err));
                } else {
                    s.toast = Some(tr(lang, "Opened Feedback / Complaints form in your browser.").into());
                }
            } else {
                s.toast = Some(tr(lang, "Opened Feedback / Complaints form in your browser.").into());
            }
        })
        .child(icon(&ICON_FEEDBACK, 15.5).color(text_muted()))
        .child(text(tr(lang, "Feedback / Complaints")).truncate().font(ui_style(lang, 12.5, 500.).lh(16.)).color(text_muted()))
        .child(el().grow(1.))
        .child(icon(&ICON_EXTERNAL, 13.).color(text_dim()));

    let mut footer = col().w_full().px(12.).pt(8.).pb(12.).gap(5.)
        .border_sides([1., 0., 0., 0.], text_primary().alpha(0.07));
    if crate::updates::ready() || crate::updates::available().is_some() {
        footer = footer.child(Button::new(tr(lang, "Update ready"))
            .on_press(|s: &mut CompanionState| {
                s.menu_open = false;
                s.tab = ActiveTab::Models;
                s.settings_page = 4;
            }).build(k).key("show-updates"));
    }
    let footer = footer.child(ultra_button).child(shortcut_button).child(model).child(feedback_button);

    let sidebar = if blurred && cfg!(target_os = "macos") {
        col().fill(bg_sidebar().alpha(0.90)).system_material(rune::SystemMaterial::Sidebar)
    } else if blurred {
        col().fill(bg_sidebar().alpha(0.88))
    } else {
        col().gradient(bg_surface(), bg_sidebar())
    };
    sidebar
        .key("sidebar")
        .w(layout::SIDEBAR)
        .h_full()
        .border_sides([0., 1., 0., 0.], text_primary().alpha(0.075))
        .children(titlebar)
        .child(brand)
        .child(nav)
        .child(text(tr(lang, "Recent activity")).px(23.).pt(24.).pb(9.)
            .font(ui_style(lang, 12.5, 520.).lh(17.)).color(text_dim()))
        .child(
            runs_list
                .px(12.)
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default()).clip_rounded(0.),
        )
        .child(footer)
}

pub(super) fn ultra_fast_switch(s: &CompanionState, k: &Kit, key: &'static str) -> El {
    Switch::new(s.cfg_snapshot.ultra_fast_mode).web()
        .key(key)
        .label(tr(s.lang(), "Ultra-fast mode"))
        .hide_label()
        .track_on_color(accent())
        .on_toggle(CompanionState::toggle_ultra_fast)
        .build(k)
}

pub(super) fn ultra_shortcut(s: &CompanionState, k: &Kit, key: &'static str) -> El {
    let lang = s.lang();
    let ink = if s.cfg_snapshot.ultra_fast_mode { text_primary() } else { text_muted() };
    // Keep the entire row inside the switch's keyboard and pointer target.
    ultra_fast_switch(s, k, key)
        .h(40.).px(10.).justify_end().items_center()
        .hover(bg_hover())
        .child(row().pin(Some(10.), Some(0.), None, Some(0.)).items_center().gap(10.)
            .a11y_hidden()
            .child(icon(&ICON_BOLT, 17.).color(ink))
            .child(text(tr(lang, "Ultra-fast")).font(ui_style(lang, 13., 500.)).color(ink)))
}
