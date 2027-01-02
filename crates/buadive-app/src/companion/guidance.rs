//! The times beside each model and effort: a whole task, from the end of the request until it is done.
//! Kept apart for each provider, even when two of them offer the same model.
use super::*;
use buadive_agent::loop_time::{self, LoopTiming};

/// The efforts worth choosing between.
pub(super) const LEVELS: [ReasoningEffort; 3] = [ReasoningEffort::Low, ReasoningEffort::Medium, ReasoningEffort::High];

/// Benchmark medians from the developer's PC, shown until this PC has measured its own.
const REFERENCE: &str = include_str!("../../../../docs/loop-times.csv");

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Measured {
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub ms: u64,
    pub runs: usize,
    /// On this PC, not the developer's.
    pub own: bool,
}

pub(super) fn reference() -> Vec<Measured> {
    REFERENCE.lines().skip(1).filter_map(|line| {
        let cells: Vec<_> = line.split(',').map(str::trim).collect();
        let &[provider, model, effort, ms, runs] = cells.as_slice() else { return None };
        Some(Measured { provider: provider.into(), model: model.into(), effort: effort.into(),
            ms: ms.parse().ok()?, runs: runs.parse().ok()?, own: false })
    }).collect()
}

/// This PC's own benchmark comes first, and the reference fills in what it has not measured.
pub(super) fn times(timings: &[LoopTiming]) -> Vec<Measured> {
    let mut all: Vec<_> = loop_time::compare(timings).into_iter().filter(|r| !r.passed_ms.is_empty())
        .map(|r| Measured { provider: r.median.provider, model: r.median.model, effort: r.median.effort,
            ms: r.median.total_ms, runs: r.passed_ms.len(), own: true }).collect();
    all.extend(reference());
    all
}

fn time_of<'a>(times: &'a [Measured], kind: &ProviderKind, model: &str, effort: ReasoningEffort) -> Option<&'a Measured> {
    times.iter().find(|t| (t.provider.as_str(), t.model.as_str(), t.effort.as_str()) == (kind.id(), model, effort.as_str()))
}

/// Whether a GPT model is version 6 or later, or a Claude model version 5 or later. `None` for other makers.
pub(super) fn is_recent(id: &str) -> Option<bool> {
    let id = id.rsplit('/').next().unwrap_or(id).to_ascii_lowercase();
    let version = id.split(|c: char| !c.is_ascii_digit()).find_map(|n| n.parse::<u32>().ok());
    if ["claude", "sonnet", "opus", "haiku", "fable"].iter().any(|name| id.contains(name)) {
        // A bare name such as "sonnet" means the newest one.
        Some(version.is_none_or(|v| v >= 5))
    } else if id.contains("gpt-oss") {
        None
    } else if id.contains("gpt") {
        Some(version.is_none_or(|v| v >= 6))
    } else if id.starts_with('o') && id[1..].starts_with(|c: char| c.is_ascii_digit()) {
        Some(false)
    } else {
        None
    }
}

/// GPT 6 and Claude 5 onwards, and always the model in use. A provider with neither shows what it has.
pub(super) fn shown_models(models: Vec<ModelInfo>, current: &str) -> Vec<ModelInfo> {
    let has_recent = models.iter().any(|m| is_recent(&m.id) == Some(true));
    let shown: Vec<_> = models.iter().filter(|m| {
        m.id == current || is_recent(&m.id).unwrap_or(!has_recent)
    }).cloned().collect();
    if shown.iter().all(|m| m.id == current) { models } else { shown }
}

/// Low, Medium and High, and the effort in use if it is another one.
pub(super) fn shown_efforts(efforts: &mut Vec<ReasoningEffort>, current: ReasoningEffort) {
    let mut seen = Vec::new();
    efforts.retain(|e| {
        let keep = (LEVELS.contains(e) || *e == current) && !seen.contains(e);
        seen.push(*e);
        keep
    });
}

fn profile(id: &str) -> (&'static str, &'static str) {
    let m = id.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| m.contains(word));
    if has(&[
        "haiku", "hydrogen", "flash", "-mini", "luna", "terra", "helium",
    ]) {
        ("Fast", "Simple clicks, navigation and short requests")
    } else if has(&["opus", "astra", "carbon", "fable", "orchestrator"]) {
        ("Slower", "Complex analysis, debugging and multi-step tasks")
    } else if has(&["neon"]) {
        ("Balanced", "Visual tasks and screen interpretation")
    } else {
        ("Balanced", "Forms, editing and multi-step desktop work")
    }
}

/// The time beside a model's name in the picker.
pub(super) fn compact(times: &[Measured], kind: &ProviderKind, id: &str, effort: ReasoningEffort) -> String {
    match time_of(times, kind, id, effort) {
        Some(t) => format!("{} {:.1} s", effort.label(), t.ms as f64 / 1000.),
        None => "no time yet".to_owned(),
    }
}

pub(super) fn panel(s: &CompanionState, k: &Kit, levels: &[ReasoningEffort]) -> El {
    let cfg = &s.cfg_snapshot;
    let mut guide = col()
        .key("effort-guide")
        .w_full()
        .gap(8.)
        .px(14.)
        .py(12.)
        .fill(bg_void());
    if cfg.supports_auto_effort()
        && [
            ReasoningEffort::Low,
            ReasoningEffort::Medium,
            ReasoningEffort::High,
        ]
        .iter()
        .all(|e| levels.contains(e))
    {
        let note = if cfg.ultra_fast_mode {
            "Turn off Ultra-fast to use automatic effort."
        } else if cfg.provider == ProviderKind::Claude {
            "Keeps your model. Claude Code can restart and reload context when effort changes."
        } else {
            "Keeps your model. Switching effort can add delay. Simple tasks use Low, routine work Medium and complex tasks High."
        };
        guide = guide.child(toggle_row(
            "Auto effort · may be slower",
            note,
            cfg.uses_auto_effort(),
            "sw-auto-effort",
            |s: &mut CompanionState| {
                if s.cfg_snapshot.ultra_fast_mode {
                    s.toast = Some("Turn off Ultra-fast first.".into());
                    return;
                }
                s.cfg_snapshot.auto_effort = !s.cfg_snapshot.auto_effort;
                s.commit_config(true);
            },
            k,
        ));
    }
    guide = guide.child(
        text(format!("Suggested use · {}", profile(&cfg.model).1))
            .wrap()
            .font(inter_style(13., 540.))
            .color(text_primary()),
    );
    let times = times(&s.bench.timings);
    let row_of = |effort: ReasoningEffort| {
        let purpose = match effort {
            ReasoningEffort::None => "Direct actions",
            ReasoningEffort::Low => "Quick commands",
            ReasoningEffort::Medium => "Everyday work",
            ReasoningEffort::High => "Detailed analysis",
            ReasoningEffort::XHigh => "Hard problems",
        };
        let selected = !cfg.uses_auto_effort() && cfg.reasoning_effort == effort;
        let value = match time_of(&times, &cfg.provider, &cfg.model, effort) {
            Some(t) => format!("{:.1} s · {}", t.ms as f64 / 1000., if t.own { "your PC" } else { "developer's PC" }),
            None => "No time yet".into(),
        };
        let tint = if selected { accent() } else { text_muted() };
        row().w_full().items_center().gap(6.).flex_wrap()
            .child(text(effort.label()).w(62.).font(inter_style(12.5, 560.)).color(tint))
            .child(text(purpose).font(inter_style(12.5, 440.)).color(tint))
            .child(el().grow(1.))
            .child(text(value).wrap().font(inter_style(12.5, 480.)).color(tint))
    };
    let rows: Vec<_> = if levels.is_empty() { vec![cfg.reasoning_effort] } else { levels.to_vec() };
    guide = guide.children(rows.into_iter().map(row_of));
    guide.child(field_label("Time for one small task, from the end of the request until it is done. The Benchmark page times any model on your PC."))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn model(id: &str) -> ModelInfo {
        ModelInfo { id: id.into(), name: id.into(), description: String::new(), supported_efforts: vec!["low".into()] }
    }

    fn ids(models: Vec<ModelInfo>) -> Vec<String> {
        models.into_iter().map(|m| m.id).collect()
    }

    #[test]
    fn only_gpt_6_and_claude_5_onwards_are_shown() {
        for id in ["gpt-6.3-astra", "gpt-6-luna", "openai/gpt-7", "claude-sonnet-5-6", "claude-opus-5-5", "sonnet"] {
            assert_eq!(is_recent(id), Some(true), "{id}");
        }
        for id in ["gpt-5.6-luna", "gpt-4o-mini", "chatgpt-4o-latest", "o3", "o4-mini", "claude-sonnet-4-6", "claude-3-5-sonnet", "sonnet-4.5"] {
            assert_eq!(is_recent(id), Some(false), "{id}");
        }
        for id in ["gemini-helium", "gpt-oss-120b", "opencode/big-pickle", "auto"] {
            assert_eq!(is_recent(id), None, "{id}");
        }
        let list = || ["gemini-helium", "claude-opus-5-6", "gpt-5.6-luna", "gpt-6-sol"].map(model).to_vec();
        assert_eq!(ids(shown_models(list(), "gpt-6-sol")), ["claude-opus-5-6", "gpt-6-sol"]);
        // The model in use never disappears from its own list.
        assert_eq!(ids(shown_models(list(), "gpt-5.6-luna")), ["claude-opus-5-6", "gpt-5.6-luna", "gpt-6-sol"]);
        // A provider with no GPT or Claude keeps its own models, and no list is ever left empty.
        assert_eq!(ids(shown_models(["auto", "sonnet-4.5"].map(model).to_vec(), "x")), ["auto"]);
        assert_eq!(ids(shown_models(vec![model("gpt-5.4-mini")], "x")), ["gpt-5.4-mini"]);
        assert_eq!(ids(shown_models(["gpt-5.4", "gpt-5.4-mini"].map(model).to_vec(), "gpt-5.4")), ["gpt-5.4", "gpt-5.4-mini"]);
    }

    #[test]
    fn low_medium_and_high_are_offered_and_the_effort_in_use() {
        let all = vec![ReasoningEffort::None, ReasoningEffort::Low, ReasoningEffort::Medium, ReasoningEffort::High, ReasoningEffort::XHigh];
        let mut shown = all.clone();
        shown_efforts(&mut shown, ReasoningEffort::Medium);
        assert_eq!(shown, LEVELS);
        let mut shown = all;
        shown_efforts(&mut shown, ReasoningEffort::XHigh);
        assert_eq!(shown[3], ReasoningEffort::XHigh);
    }

    #[test]
    fn times_come_from_this_pc_before_the_developers() {
        let run = |total_ms, success| LoopTiming {
            provider: "codex".into(), model: "gpt-6.1-terra".into(), effort: "low".into(), benchmark: true, total_ms, success, ..Default::default()
        };
        let (kind, low) = (ProviderKind::Codex, ReasoningEffort::Low);
        assert_eq!(compact(&times(&[]), &kind, "gpt-6.1-terra", low), "Low 3.6 s");
        let own = times(&[run(2000, true), run(9000, true), run(100, false), run(2500, true)]);
        assert_eq!(compact(&own, &kind, "gpt-6.1-terra", low), "Low 2.5 s");
        assert!(time_of(&own, &kind, "gpt-6.1-terra", low).unwrap().own);
        assert!(!time_of(&own, &kind, "gpt-6.1-terra", ReasoningEffort::Medium).unwrap().own);
        // Refused runs leave no time, and another provider's is never borrowed.
        assert_eq!(compact(&times(&[run(100, false)]), &kind, "gpt-6.1-terra", low), "Low 3.6 s");
        assert_eq!(compact(&own, &ProviderKind::OpenAiByok, "gpt-6.1-terra", low), "no time yet");
        assert_eq!(compact(&own, &ProviderKind::Claude, "claude-opus-5-6", low), "no time yet");
        assert_eq!(reference().len(), REFERENCE.lines().count() - 1);
    }

    #[test]
    fn auto_switch_keeps_model_and_manual_choice_exits() {
        let mut state = CompanionState::preview_demo();
        state.tab = ActiveTab::Models;
        state.cfg_snapshot.ultra_fast_mode = false;
        let model = state.cfg_snapshot.model.clone();
        let mut rt = preview_runtime(state, (1150., 950.), 1.);
        rt.frame(0.);
        rt.click("sw-auto-effort");
        assert!(rt.state.cfg_snapshot.uses_auto_effort());
        assert_eq!(rt.state.cfg_snapshot.model, model);
        rt.state.select_effort(ReasoningEffort::Low);
        assert!(!rt.state.cfg_snapshot.uses_auto_effort());
    }
}
