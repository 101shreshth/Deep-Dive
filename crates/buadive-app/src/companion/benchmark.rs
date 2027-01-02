//! Times the whole loop, from the end of a request until the task is done, and compares models on it.
use super::*;
use buadive_agent::loop_time::{self, Comparison, LoopTiming};
use buadive_agent::sandbox::{run_benchmark, BenchmarkRun};
use buadive_core::{LimitReset, PlanLimit};
use std::time::Instant;

pub(super) static STOPWATCH: Icon = Icon {
    name: "benchmark", view: 16.,
    body: r#"<path d="M6 0h4v2H9v1h2v1h2v2h1v6h-1v2h-2v1H5v-1H3v-2H2V6h1V4h2V3h2V2H6z M5 5v1H4v6h1v1h6v-1h1V6h-1V5z M7 6h2v3h2v2H7z" fill="currentColor"/>"#,
};

/// The order of `LoopTiming::stages`. Checked for colour blindness in this order on the card's navy.
const STAGES: [(&str, u32); 5] = [("Hearing you", 0x9A7BE8), ("Getting ready", 0xB8862F),
    ("Waiting for the model", 0x2C9CC4), ("Actions", 0xE0656F), ("Checking the screen", 0x4C7BE0)];

#[derive(Clone, Debug, PartialEq)]
struct Pick {
    provider: ProviderKind,
    model: String,
    effort: ReasoningEffort,
}

impl Pick {
    /// The saved choice of model stays as it is. This is a copy for one run.
    fn settings(&self, base: &AppConfig) -> AppConfig {
        AppConfig {
            provider: self.provider.clone(),
            model: self.model.clone(),
            reasoning_effort: self.effort,
            auto_effort: false,
            max_steps: 12,
            ..base.clone()
        }
    }
}

/// A plan that ran out during the benchmark, and the runs it took with it.
struct Limited {
    pick: Pick,
    limit: PlanLimit,
    skipped: usize,
}

impl Limited {
    /// Trying again would only be refused.
    fn covers(&self, pick: &Pick) -> bool {
        self.pick.provider == pick.provider && (self.limit.whole_plan || self.pick.model == pick.model)
    }

    fn note(&self, lang: UiLanguage, model: &str) -> String {
        let name = if self.limit.whole_plan { self.pick.provider.short_name() } else { model };
        let why = match (&self.limit.resets, self.limit.needs_credits) {
            (_, true) => i18n::needs_credits(lang, name),
            (Some(LimitReset::At(time)), _) => i18n::limit_until(lang, name, time),
            (Some(LimitReset::In(delay)), _) => i18n::limit_for(lang, name, delay),
            (None, _) => i18n::limit_reached(lang, name),
        };
        format!("{why} {}", i18n::runs_not_counted(lang, self.skipped))
    }
}

struct Progress {
    pick: Pick,
    run: usize,
    total: usize,
    /// None while the model gets ready and the test window opens, which are not timed.
    elapsed_ms: Option<u64>,
}

pub(super) struct Bench {
    pub(super) timings: Vec<LoopTiming>,
    picks: Vec<Pick>,
    runs: usize,
    progress: Option<Progress>,
    stop: Arc<AtomicBool>,
    note: String,
}

impl Default for Bench {
    fn default() -> Self {
        Self { timings: Vec::new(), picks: Vec::new(), runs: 3, progress: None, stop: Default::default(), note: String::new() }
    }
}

impl Bench {
    /// With the times saved on this PC, which the model settings also show.
    pub(super) fn load() -> Self {
        Self { timings: loop_time::load(&loop_time::path()), ..Default::default() }
    }

    pub(super) fn running(&self) -> bool {
        self.progress.is_some()
    }

    fn toggle(&mut self, pick: Pick) {
        match self.picks.iter().position(|p| *p == pick) {
            Some(i) => { self.picks.remove(i); }
            None => self.picks.push(pick),
        }
    }
}

/// Every model takes a turn before any goes again, and every other round runs backwards,
/// so a slow moment on the network is not charged to one model.
fn schedule(picks: &[Pick], runs: usize) -> Vec<Pick> {
    (0..runs).flat_map(|round| {
        let mut turn = picks.to_vec();
        if round % 2 == 1 { turn.reverse(); }
        turn
    }).collect()
}

fn csv(rows: &[Comparison]) -> String {
    let mut out = String::from("Provider,Model,Effort,Median_ms,Fastest_ms,Slowest_ms,Passed,Runs,First_action_ms,Ready_ms,Model_ms,Actions_ms,Checks_ms,Steps\n");
    for r in rows {
        let (m, [_, ready, model, actions, checks]) = (&r.median, r.median.stages());
        let times = |ms: Option<&u64>| ms.map(u64::to_string).unwrap_or_default();
        out += &format!("{},{},{},{},{},{},{},{},{},{ready},{model},{actions},{checks},{}\n", m.provider, m.model, m.effort,
            if r.passed_ms.is_empty() { String::new() } else { m.total_ms.to_string() },
            times(r.passed_ms.first()), times(r.passed_ms.last()), r.passed_ms.len(), r.runs, times(m.first_action_ms.as_ref()), m.steps);
    }
    out
}

/// The developer's times for the models this page lists, fastest first. Shown until this PC has its own.
fn earlier(listed: &[(String, Vec<Pick>)]) -> Vec<guidance::Measured> {
    let listed: Vec<_> = listed.iter().flat_map(|(_, picks)| picks).collect();
    let is_listed = |t: &guidance::Measured| listed.iter().any(|p| p.provider.id() == t.provider && p.model == t.model);
    let mut rows = guidance::reference();
    // Before signing in there is nothing to match, so the list shows what it can offer.
    rows.retain(|t| if listed.is_empty() { guidance::is_recent(&t.model) == Some(true) } else { is_listed(t) });
    rows.sort_by_key(|t| t.ms);
    rows
}

impl CompanionState {
    pub(super) fn open_benchmark(&mut self) {
        self.tab = ActiveTab::Benchmark;
        self.reload_benchmark();
        if self.bench.picks.is_empty() {
            self.bench.picks.push(self.current_pick());
        }
    }

    pub(super) fn reload_benchmark(&mut self) {
        if self.deps.is_some() && !self.bench.running() {
            self.bench.timings = loop_time::load(&loop_time::path());
        }
    }

    /// The time is saved just after a task ends.
    pub(super) fn reload_benchmark_soon(&self) {
        let (Some(deps), Some(handle)) = (&self.deps, self.app_handle.clone()) else { return };
        if self.tab != ActiveTab::Benchmark { return; }
        deps.runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            handle.update(|s, _| s.reload_benchmark());
        });
    }

    fn current_pick(&self) -> Pick {
        let cfg = &self.cfg_snapshot;
        Pick { provider: cfg.provider.clone(), model: cfg.model.clone(), effort: cfg.reasoning_effort }
    }

    /// Every model that can run now, with the efforts worth comparing.
    fn benchmark_choices(&self) -> Vec<(String, Vec<Pick>)> {
        let current = self.current_pick();
        let mut models: Vec<_> = self.providers.iter()
            .filter(|p| p.installed && p.outdated.is_none() && p.signed_in != Some(false))
            .flat_map(|p| {
                let models = if p.models.is_empty() { fallback_models(&p.kind) } else { p.models.clone() };
                models.into_iter().map(|m| (p.kind.clone(), m)).collect::<Vec<_>>()
            }).collect();
        // GPT 6 and Claude 5 onwards, and the model in use. Without either, whatever there is.
        let recent = |id: &str| guidance::is_recent(id) == Some(true);
        if models.iter().any(|(_, m)| recent(&m.id)) {
            models.retain(|(provider, m)| recent(&m.id) || (provider, &m.id) == (&current.provider, &current.model));
        }
        models.into_iter()
            .map(|(provider, m)| {
                let pick = |effort| Pick { provider: provider.clone(), model: m.id.clone(), effort };
                let mut picks: Vec<_> = [ReasoningEffort::Low, ReasoningEffort::Medium, ReasoningEffort::High].into_iter()
                    .filter(|e| m.supported_efforts.iter().any(|s| s == e.as_str())).map(pick).collect();
                if (&current.provider, &current.model) == (&provider, &m.id) && !picks.contains(&current) {
                    picks.push(current.clone());
                } else if picks.is_empty() {
                    picks.push(pick(ReasoningEffort::Low));
                }
                (m.name, picks)
            }).collect()
    }

    fn start_benchmark(&mut self) {
        let (Some(deps), Some(handle)) = (self.deps.clone(), self.app_handle.clone()) else { return };
        if self.bench.running() || self.test_running || self.bench.picks.is_empty() || deps.harness.is_running() { return; }
        let plan = schedule(&self.bench.picks, self.bench.runs);
        let total = plan.len();
        self.bench.stop = Default::default();
        self.bench.note.clear();
        self.bench.progress = Some(Progress { pick: plan[0].clone(), run: 1, total, elapsed_ms: None });
        let (stop, lang) = (Arc::clone(&self.bench.stop), self.lang());
        let base = deps.config.read().clone();
        let runtime = deps.runtime.clone();
        runtime.spawn(async move {
            // Its own conversation, history and memory: the user's session never sees the test.
            // The live status is shared, so the pill shows the run and nothing else starts meanwhile.
            let folder = std::env::temp_dir().join(format!("deep-dive-benchmark-{}", std::process::id()));
            let mut executor = deps.harness.executor.clone();
            executor.memory = buadive_core::memory::MemoryStore::in_dir(folder.clone());
            let mut harness = AgentHarness::new(buadive_providers::ProviderEngine::new(), executor,
                buadive_core::TraceStore::new(), SteeringHub::new());
            harness.live_status = Arc::clone(&deps.harness.live_status);
            harness.fixed_effort = true;
            let epoch = deps.hub.cancel_epoch();
            let stopped = || stop.load(Ordering::Relaxed) || deps.hub.cancel_epoch() != epoch;
            let (mut ready, mut broken, mut problems) = (Vec::new(), Vec::new(), Vec::new());
            let mut limited: Vec<Limited> = Vec::new();
            for (i, pick) in plan.into_iter().enumerate() {
                if stopped() { break; }
                if broken.contains(&pick) { continue; }
                if let Some(limit) = limited.iter_mut().find(|l| l.covers(&pick)) {
                    limit.skipped += 1;
                    continue;
                }
                let cfg = pick.settings(&base);
                let shown = pick.clone();
                handle.update(move |s, _| s.bench.progress = Some(Progress { pick: shown, run: i + 1, total, elapsed_ms: None }));
                // Normal use also warms the model before the command arrives.
                if !ready.contains(&pick) {
                    let _ = tokio::time::timeout(Duration::from_secs(30), harness.prepare_for_activation(&cfg)).await;
                    ready.push(pick.clone());
                }
                if stopped() { break; }
                let run = run_benchmark(&harness, &cfg);
                tokio::pin!(run);
                let (opened, mut clock) = (Instant::now(), None);
                let result = loop {
                    tokio::select! {
                        result = &mut run => break result,
                        _ = tokio::time::sleep(Duration::from_millis(100)) => {}
                    }
                    if stopped() || opened.elapsed() > Duration::from_secs(120) { harness.hub.request_cancel(); }
                    if clock.is_none() && harness.is_running() { clock = Some(Instant::now()); }
                    let elapsed = clock.map(|c: Instant| c.elapsed().as_millis() as u64);
                    handle.update(move |s, _| if let Some(p) = &mut s.bench.progress { p.elapsed_ms = elapsed; });
                };
                match result {
                    Ok(BenchmarkRun::Limited(limit)) => limited.push(Limited { pick, limit, skipped: 1 }),
                    Ok(BenchmarkRun::Timed(timing)) => {
                        if let Err(e) = loop_time::append(&loop_time::path(), timing.clone()) {
                            problems.push(e.to_string());
                        }
                        handle.update(move |s, _| s.bench.timings.push(timing));
                    }
                    Err(_) if stopped() => break,
                    Err(e) => {
                        problems.push(format!("{} · {}: {e:#}", pick.model, pick.effort.as_str()));
                        broken.push(pick);
                    }
                }
            }
            if stopped() { problems.insert(0, tr(lang, "Stopped. Finished runs are kept.").into()); }
            harness.providers.shutdown_all().await;
            let _ = std::fs::remove_dir_all(folder);
            handle.update(move |s, _| {
                s.bench.progress = None;
                problems.extend(limited.iter().map(|l| l.note(lang, sidebar_model_name(s, &l.pick.model).as_str())));
                s.bench.note = problems.join("\n");
                s.sync_from_live();
            });
        });
    }

    fn clear_benchmark(&mut self, benchmark: bool) {
        if let Err(e) = loop_time::clear(&loop_time::path(), benchmark) {
            self.toast = Some(e.to_string());
        }
        self.reload_benchmark();
    }

    /// Invented numbers for the headless previews.
    pub(super) fn sample_benchmark(&mut self, screen: &str) {
        self.tab = ActiveTab::Benchmark;
        self.live_status.running = false;
        self.voice_ui.listening = false;
        self.bench.picks = self.benchmark_choices().into_iter().take(3).filter_map(|(_, picks)| picks.into_iter().next()).collect();
        if screen == "benchmark-empty" { return; }
        if screen == "benchmark-limit" {
            let limit = |text: &str, pick: Pick, skipped| buadive_core::plan_limit(text).map(|limit| Limited { pick, limit, skipped });
            let pick = |model: &str| Pick { provider: ProviderKind::Claude, model: model.into(), effort: ReasoningEffort::Low };
            let lang = self.lang();
            self.bench.note = [limit("You've hit your 5-hour limit · resets 11:50pm", pick("claude-sonnet-5-6"), 24),
                limit("Fable 5.2 requires usage credits.", pick("claude-fable-5-2"), 3)].into_iter().flatten()
                .map(|l| l.note(lang, &sidebar_model_name(self, &l.pick.model))).collect::<Vec<_>>().join("\n");
        }
        if screen == "benchmark-running" {
            let pick = self.bench.picks.first().cloned().unwrap_or_else(|| self.current_pick());
            self.bench.progress = Some(Progress { pick, run: 2, total: 9, elapsed_ms: Some(3400) });
        }
        for (i, pick) in self.bench.picks.clone().into_iter().enumerate() {
            for run in 0..3u64 {
                let slower = i as u64 * 1900 + run * 420;
                self.bench.timings.push(LoopTiming {
                    at: 1_798_800_000, provider: pick.provider.id().into(), model: pick.model.clone(), effort: pick.effort.as_str().into(),
                    benchmark: true, spoken: false, success: i + (run as usize) < 4, steps: 1 + i, model_calls: 1 + i,
                    hearing_ms: 0, ready_ms: 260, actions_ms: 980, checks_ms: 310, total_ms: 4300 + slower, first_action_ms: Some(2100 + slower),
                });
                self.bench.timings.push(LoopTiming {
                    at: 1_798_800_000 + slower as i64, provider: pick.provider.id().into(), model: pick.model.clone(), effort: "medium".into(),
                    spoken: run != 1, success: true, steps: 2, model_calls: 2, hearing_ms: if run != 1 { 820 } else { 0 },
                    ready_ms: 240, actions_ms: 700 + run * 500, checks_ms: 400, total_ms: 5200 + slower, first_action_ms: Some(3000),
                    benchmark: false,
                });
            }
        }
    }
}

fn swatch(color: u32) -> El {
    el().size(9., 9.).fill(Color::srgb(color))
}

fn legend(lang: UiLanguage, spoken: bool) -> El {
    row().w_full().flex_wrap().gap(14.).children(STAGES.iter().enumerate().filter(|(i, _)| *i > 0 || spoken)
        .map(|(_, (name, color))| row().gap(6.).items_center().child(swatch(*color)).child(field_label(tr(lang, name)))))
}

/// One bar, as long as its share of the slowest. Hovering it gives every stage.
fn bar(lang: UiLanguage, parts: &[(u64, u32)], total: u64, longest: u64) -> El {
    let help = parts.iter().filter(|(ms, _)| *ms > 0)
        .filter_map(|(ms, color)| Some(format!("{} {}", tr(lang, STAGES.iter().find(|s| s.1 == *color)?.0), i18n::duration_secs_1(lang, *ms))))
        .collect::<Vec<_>>().join(" · ");
    let bar = row().w_full().h(12.).gap(2.)
        .children(parts.iter().filter(|(ms, _)| *ms > 0)
            .map(|(ms, color)| el().h(12.).min_w(0.).flex_basis(0.).grow(*ms as f32).fill(Color::srgb(*color))))
        .children((longest > total).then(|| el().h(12.).min_w(0.).flex_basis(0.).grow((longest - total) as f32)));
    if help.is_empty() { bar } else { bar.help(help) }
}

fn staged(t: &LoopTiming) -> Vec<(u64, u32)> {
    t.stages().into_iter().zip(STAGES).map(|(ms, (_, color))| (ms, color)).collect()
}

fn result_row(lang: UiLanguage, key: String, name: &str, time: &str, bar: El, detail: &str) -> El {
    col().key(key).w_full().gap(6.).py(6.)
        .child(row().w_full().gap(10.).items_center()
            .child(text(name.to_owned()).truncate().grow(1.).shrink().min_w(0.).font(style_for_text(name, 14., 530.).lh(19.)).color(text_primary()))
            .child(text(time.to_owned()).font(ui_style(lang, 15., 620.).lh(20.)).color(text_primary())))
        .child(bar)
        .children((!detail.is_empty()).then(|| field_label(detail)))
}

fn effort_name(lang: UiLanguage, effort: &str) -> String {
    ReasoningEffort::from_str_loose(effort).map_or_else(|| effort.to_owned(), |e| i18n::effort_label(lang, e).into())
}

fn name_of(s: &CompanionState, t: &LoopTiming) -> String {
    if t.model_calls == 0 && !t.benchmark { return tr(s.lang(), "On this PC, without a model").into(); }
    format!("{} · {}", sidebar_model_name(s, &t.model), effort_name(s.lang(), &t.effort))
}

fn chip(label: &str, name: String, on: bool, key: String, press: impl Fn(&mut CompanionState) + 'static) -> El {
    row().key(key).role("button").label(name).h(28.).px(11.).center()
        .fill(if on { accent().alpha(0.2) } else { bg_code() })
        .border(1.5, if on { accent() } else { border_subtle() }).hover(bg_hover())
        .on_press(press)
        .child(text(label.to_owned()).font(style_for_text(label, 12.5, if on { 600. } else { 480. }).lh(16.))
            .color(if on { text_primary() } else { text_muted() }))
}

fn chooser(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let lang = s.lang();
    let choices = s.benchmark_choices();
    let mut card = col().w_full().gap(12.)
        .child(field_label(tr(lang, "Each run does the same small task in a test window: type, submit, flip a switch and press a button.")));
    if choices.is_empty() {
        return card.child(field_label(tr(lang, if s.discovering_providers { "Checking…" }
            else { "Sign in to a provider in Settings to compare models." })));
    }
    let fastest: Vec<Pick> = choices.iter().filter_map(|(_, picks)| picks.iter().find(|p| p.effort == ReasoningEffort::Low).cloned()).collect();
    card = card.child(row().w_full().flex_wrap().gap(8.)
        .child(Button::new(tr(lang, "My current model")).variant(ButtonVariant::Neutral)
            .on_press(|s: &mut CompanionState| s.bench.picks = vec![s.current_pick()]).build(k).key("bench-current"))
        .child(Button::new(tr(lang, "Every model at Low")).variant(ButtonVariant::Neutral)
            .on_press(move |s: &mut CompanionState| s.bench.picks = fastest.clone()).build(k).key("bench-all")));
    card = card.child(col().w_full().gap(4.).children(choices.into_iter().enumerate().map(|(i, (name, picks))| {
        let chips = row().flex_wrap().gap(6.).children(picks.into_iter().map(|pick| {
            let on = s.bench.picks.contains(&pick);
            let effort = i18n::effort_label(lang, pick.effort);
            chip(effort, format!("{name} · {effort}"), on, format!("bench-{i}-{}", pick.effort.as_str()),
                move |s: &mut CompanionState| s.bench.toggle(pick.clone()))
        }));
        let title = text(name.clone()).truncate().font(style_for_text(&name, 13.5, 510.).lh(18.)).color(text_primary());
        if stack {
            col().w_full().gap(6.).py(5.).child(title).child(chips)
        } else {
            row().w_full().gap(12.).items_center().py(3.).child(title.grow(1.).shrink().min_w(0.)).child(chips)
        }
    })));
    let count = s.bench.picks.len() * s.bench.runs;
    card.child(row().w_full().flex_wrap().items_center().gap(8.)
            .child(field_label(tr(lang, "Runs each")))
            .children([1, 3, 5].map(|n| chip(&n.to_string(), format!("{} · {n}", tr(lang, "Runs each")), s.bench.runs == n,
                format!("bench-runs-{n}"), move |s: &mut CompanionState| s.bench.runs = n)))
            .child(el().grow(1.))
            .child(Button::new(&i18n::start_runs(lang, count)).variant(ButtonVariant::Contrast).control_size(ControlSize::Large)
                .disabled(count == 0 || s.live_status.running || s.test_running)
                .on_press(|s: &mut CompanionState| s.start_benchmark()).build(k).key("bench-start")))
        .child(field_label(tr(lang, "Uses your plan like normal tasks do. Leave the test window alone until it finishes.")))
}

fn timer(s: &CompanionState, k: &Kit, p: &Progress) -> El {
    let lang = s.lang();
    let status = format!("{} · {} · {}", i18n::run_of(lang, p.run, p.total), sidebar_model_name(s, &p.pick.model), i18n::effort_label(lang, p.pick.effort));
    let clock = p.elapsed_ms.map_or_else(|| tr(lang, "Getting the model ready…").to_owned(), |ms| i18n::duration_secs_1(lang, ms));
    let size = if p.elapsed_ms.is_some() { 46. } else { 22. };
    col().w_full().gap(10.)
        .child(row().w_full().h(54.).items_center()
            .child(text(clock.clone()).font(style_for_text(&clock, size, 640.).lh(54.)).color(text_primary())))
        .child(text(status.clone()).font(style_for_text(&status, 14., 520.).lh(19.)).color(text_primary()).wrap())
        .child(row().w_full().h(6.).fill(bg_code())
            .children((p.run > 1).then(|| el().h(6.).flex_basis(0.).grow((p.run - 1) as f32).fill(accent())))
            .child(el().h(6.).flex_basis(0.).grow((p.total + 1 - p.run) as f32)))
        .child(field_label(tr(lang, "Leave the test window alone until it finishes.")))
        .child(row().child(Button::new(tr(lang, "Stop")).variant(ButtonVariant::Neutral)
            .on_press(|s: &mut CompanionState| s.bench.stop.store(true, Ordering::Relaxed)).build(k).key("bench-stop")))
}

fn results(s: &CompanionState, k: &Kit, rows: &[Comparison]) -> El {
    let lang = s.lang();
    let longest = rows.iter().filter(|r| !r.passed_ms.is_empty()).map(|r| r.median.total_ms).max().unwrap_or(1);
    let table = csv(rows);
    col().w_full().gap(10.).child(legend(lang, false))
        .child(col().w_full().gap(4.).children(rows.iter().map(|r| {
            let passed = i18n::passed_of(lang, r.passed_ms.len(), r.runs);
            let key = format!("bench-row-{}-{}", r.median.model, r.median.effort);
            if r.passed_ms.is_empty() {
                return result_row(lang, key, &name_of(s, &r.median), "–", bar(lang, &[], 0, 1), &passed);
            }
            let first = r.median.first_action_ms.map(|ms| format!(" · {}", i18n::first_action_after(lang, ms))).unwrap_or_default();
            result_row(lang, key, &name_of(s, &r.median), &i18n::duration_secs_1(lang, r.median.total_ms),
                bar(lang, &staged(&r.median), r.median.total_ms, longest), &(passed + &first))
        })))
        .child(row().w_full().flex_wrap().gap(8.)
            .child(Button::new(tr(lang, "Copy as CSV")).variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut CompanionState| s.copy_text(&table, "CSV")).build(k).key("bench-copy"))
            .child(Button::new(tr(lang, "Clear")).variant(ButtonVariant::GhostMuted).disabled(s.bench.running())
                .on_press(|s: &mut CompanionState| s.clear_benchmark(true)).build(k).key("bench-clear")))
}

fn earlier_results(s: &CompanionState) -> El {
    let lang = s.lang();
    let rows = earlier(&s.benchmark_choices());
    let longest = rows.last().map_or(1, |r| r.ms);
    col().w_full().gap(6.)
        .child(field_label(tr(lang, "Measured on the developer's PC, up to five runs each. Your own runs replace this list.")))
        .children(rows.into_iter().map(|guidance::Measured { model, effort, ms, .. }| {
            let name = format!("{} · {}", sidebar_model_name(s, &model), effort_name(lang, &effort));
            result_row(lang, format!("earlier-{model}-{effort}"), &name, &i18n::duration_secs_1(lang, ms), bar(lang, &[(ms, 0x3D69A6)], ms, longest), "")
        }))
}

fn own_tasks(s: &CompanionState, k: &Kit) -> El {
    let lang = s.lang();
    let own: Vec<_> = s.bench.timings.iter().rev().filter(|t| !t.benchmark && t.success).take(8).collect();
    let Some(typical) = loop_time::typical(&s.bench.timings) else {
        return field_label(tr(lang, "Finish a task and its time appears here. Only times are saved, never what you asked."));
    };
    let longest = own.iter().map(|t| t.total_ms).max().unwrap_or(1);
    col().w_full().gap(10.)
        .child(row().w_full().items_center().gap(12.)
            .child(text(i18n::duration_secs_1(lang, typical.total_ms)).font(ui_style(lang, 32., 640.).lh(38.)).color(text_primary()))
            .child(field_label(tr(lang, "Your typical time, from the end of your request until the task is done")).grow(1.).shrink().min_w(0.)))
        .child(legend(lang, true))
        .child(col().w_full().gap(4.).children(own.into_iter().enumerate().map(|(i, t)| {
            let how = tr(lang, if t.spoken { "Spoken" } else { "Typed" });
            let first = t.first_action_ms.map(|ms| format!(" · {}", i18n::first_action_after(lang, ms))).unwrap_or_default();
            result_row(lang, format!("own-{i}"), &name_of(s, t), &i18n::duration_secs_1(lang, t.total_ms),
                bar(lang, &staged(t), t.total_ms, longest), &format!("{how}{first}"))
        })))
        .child(row().w_full().flex_wrap().items_center().gap(8.)
            .child(field_label(tr(lang, "Only times are saved, never what you asked.")))
            .child(Button::new(tr(lang, "Clear")).variant(ButtonVariant::GhostMuted)
                .on_press(|s: &mut CompanionState| s.clear_benchmark(false)).build(k).key("own-clear")))
}

pub(super) fn pane(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let lang = s.lang();
    let rows = loop_time::compare(&s.bench.timings);
    let mut page = col().w_full().max_w(850.).gap(16.)
        .child(pixel_heading(lang, tr(lang, "Benchmark"), 1.5, 320.))
        .child(field_label(tr(lang, "Times the whole loop: from the end of your request until the task is done.")))
        .child(section_card(tr(lang, "Compare models"), match &s.bench.progress {
            Some(p) => timer(s, k, p),
            None => chooser(s, k, stack),
        }));
    if !s.bench.note.is_empty() {
        page = page.child(text(s.bench.note.clone()).font(style_for_text(&s.bench.note, 13., 480.).lh(19.)).color(accent()).wrap());
    }
    page = page.child(if rows.is_empty() {
        section_card(tr(lang, "Earlier results"), earlier_results(s))
    } else {
        section_card(tr(lang, "Results"), results(s, k, &rows))
    });
    page = page.child(section_card(tr(lang, "Your own tasks"), own_tasks(s, k)));
    col().key("benchmark-page").w_full().grow(1.).shrink().min_h(0.).scroll(ScrollSpec::default())
        .px(if stack { 16. } else { 32. }).py(20.).items_center().child(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(model: &str) -> Pick {
        Pick { provider: ProviderKind::Claude, model: model.into(), effort: ReasoningEffort::Low }
    }

    #[test]
    fn runs_take_turns_and_never_change_the_saved_model() {
        let order: Vec<_> = schedule(&[pick("a"), pick("b")], 3).into_iter().map(|p| p.model).collect();
        assert_eq!(order, ["a", "b", "b", "a", "a", "b"]);
        let base = AppConfig { auto_effort: true, ..AppConfig::default() };
        let run = pick("a").settings(&base);
        assert_eq!((run.model.as_str(), run.auto_effort, run.reasoning_effort), ("a", false, ReasoningEffort::Low));
        assert_eq!(run.confirm_dialog_enabled, base.confirm_dialog_enabled);
    }

    #[test]
    fn a_limit_skips_only_the_models_it_covers() {
        let limited = |text: &str, model: &str| Limited { pick: pick(model), limit: buadive_core::plan_limit(text).unwrap(), skipped: 4 };
        let plan = limited("You've hit your 5-hour limit · resets 11:50pm (Asia/Kolkata)", "a");
        assert!(plan.covers(&pick("a")) && plan.covers(&pick("b")));
        assert!(!plan.covers(&Pick { provider: ProviderKind::Codex, ..pick("a") }));
        assert_eq!(plan.note(UiLanguage::English, "Model A"), "Claude has reached its limit. It resets at 11:50pm. Runs skipped and not counted: 4.");
        let credits = limited("Model A requires usage credits.", "a");
        assert!(credits.covers(&Pick { effort: ReasoningEffort::High, ..pick("a") }) && !credits.covers(&pick("b")));
        assert_eq!(credits.note(UiLanguage::English, "Model A"), "Model A needs paid usage credits. Runs skipped and not counted: 4.");
        let quota = limited("Individual quota reached. Resets in 1h13m56s.", "a");
        assert_eq!(quota.note(UiLanguage::English, "Model A"), "Model A has reached its limit. It resets in 1h13m56s. Runs skipped and not counted: 4.");
    }

    #[test]
    fn earlier_results_are_the_listed_models_fastest_first() {
        let rows = earlier(&[]);
        assert!(rows.is_sorted_by_key(|t| t.ms) && !rows.is_empty());
        assert!(rows.iter().all(|t| !t.model.starts_with("gemini")));
        let only = Pick { provider: ProviderKind::Codex, ..pick("gpt-6.3-astra") };
        let rows = earlier(&[("Astra".into(), vec![only])]);
        assert_eq!(rows.iter().map(|t| (t.effort.as_str(), t.ms)).collect::<Vec<_>>(), [("high", 5380), ("low", 6384), ("medium", 6636)]);
    }

    #[test]
    fn the_copied_table_leaves_failed_times_out() {
        let run = |model: &str, success, total_ms| LoopTiming {
            provider: "claude".into(), model: model.into(), effort: "low".into(), benchmark: true, success, total_ms,
            actions_ms: 500, steps: 1, ..Default::default()
        };
        let table = csv(&loop_time::compare(&[run("a", true, 4000), run("a", true, 5000), run("b", false, 90)]));
        assert_eq!(table.lines().skip(1).collect::<Vec<_>>(),
            ["claude,a,low,5000,4000,5000,2,2,,0,4500,500,0,1", "claude,b,low,,,,0,1,,0,0,90,0,1"]);
    }
}
