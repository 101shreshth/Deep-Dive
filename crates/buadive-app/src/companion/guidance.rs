//! Planning measurements only. Keep provider identities separate even when model IDs match.
use super::*;

struct ResultRow {
    ms: u32,
    valid: usize,
    trials: usize,
    retries: usize,
}

fn measured(kind: &ProviderKind, model: &str, effort: ReasoningEffort) -> Option<ResultRow> {
    use std::sync::LazyLock;
    type Index = std::collections::HashMap<(&'static str, &'static str, &'static str), ResultRow>;
    static DATA: LazyLock<Index> = LazyLock::new(|| {
        include_str!("../../../../docs/planning.tsv")
            .lines()
            .skip(1)
            .filter_map(|line| {
                let mut f = line.split('\t');
                let k = (f.next()?, f.next()?, f.next()?);
                Some((
                    k,
                    ResultRow {
                        ms: f.next()?.parse().ok()?,
                        valid: f.next()?.parse().ok()?,
                        trials: f.next()?.parse().ok()?,
                        retries: f.next()?.parse().ok()?,
                    },
                ))
            })
            .collect()
    });
    let r = DATA.get(&(kind.id(), model, effort.as_str()))?;
    Some(ResultRow {
        ms: r.ms,
        valid: r.valid,
        trials: r.trials,
        retries: r.retries,
    })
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

fn speed(ms: u32) -> &'static str {
    match ms {
        0..=2500 => "Fast",
        2501..=4000 => "Moderate",
        _ => "Slower",
    }
}

fn rating(kind: &ProviderKind, id: &str, effort: ReasoningEffort) -> String {
    if let Some(r) = measured(kind, id, effort) {
        let retry = if r.retries > 0 { " · retry" } else { "" };
        return format!(
            "{} · {:.2} s · {}/{} valid{}",
            speed(r.ms),
            r.ms as f64 / 1000.,
            r.valid,
            r.trials,
            retry
        );
    }
    if kind == &ProviderKind::Codex && id == "gpt-6-astra" && effort == ReasoningEffort::High {
        return "Timed out · 0/1 valid".into();
    }
    let upstream = match (kind, id) {
        (ProviderKind::OpenCode, "opencode/deepseek-v4.1-flash-free") => Some(2.108),
        (ProviderKind::Antigravity, "gemini-4-neon") => Some(4.451),
        _ => None,
    };
    if let Some(ms) = upstream.filter(|_| effort == ReasoningEffort::Low) {
        return format!("Untested here · BUADive {ms:.2} s");
    }
    let expected = match effort {
        ReasoningEffort::High | ReasoningEffort::XHigh => "Slower",
        ReasoningEffort::None => "Lower overhead",
        _ => profile(id).0,
    };
    format!("Untested · {expected} expected")
}

pub(super) fn compact(kind: &ProviderKind, id: &str, effort: ReasoningEffort) -> String {
    if let Some(r) = measured(kind, id, effort) {
        return format!("{} {:.2} s", effort.label(), r.ms as f64 / 1000.);
    }
    let note = rating(kind, id, effort);
    if note.starts_with("Timed out") {
        format!("{} timed out", effort.label())
    } else {
        "Untested".to_owned()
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
            "Keeps your model. Claude Code can restart and reload context when effort changes. Sonnet 5.6 took 4.0 s switching vs 1.7 s repeating."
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
    let mut seen = Vec::new();
    for &effort in levels {
        if seen.contains(&effort) {
            continue;
        }
        seen.push(effort);
        let purpose = match effort {
            ReasoningEffort::None => "Direct actions",
            ReasoningEffort::Low => "Quick commands",
            ReasoningEffort::Medium => "Everyday work",
            ReasoningEffort::High => "Detailed analysis",
            ReasoningEffort::XHigh => "Hard problems",
        };
        let selected = !cfg.uses_auto_effort() && cfg.reasoning_effort == effort;
        let value = rating(&cfg.provider, &cfg.model, effort);
        let tint = if selected { accent() } else { text_muted() };
        guide = guide.child(
            row()
                .w_full()
                .items_center()
                .gap(6.)
                .flex_wrap()
                .child(
                    text(effort.label())
                        .w(54.)
                        .font(inter_style(12.5, 560.))
                        .color(tint),
                )
                .child(text(purpose).font(inter_style(12.5, 440.)).color(tint))
                .child(el().grow(1.))
                .child(text(value).wrap().font(inter_style(12.5, 480.)).color(tint)),
        );
    }
    if levels.is_empty() {
        guide = guide.child(field_label(&rating(
            &cfg.provider,
            &cfg.model,
            cfg.reasoning_effort,
        )));
    } else {
        guide = guide.child(field_label("Reference PC · planning time and valid plans. Task fit is an estimate. Your speed may vary."));
    }
    guide
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn estimates_and_other_providers_do_not_borrow_measured_scores() {
        assert_eq!(profile("gemini-4-carbon").0, "Slower");
        assert_eq!(profile("gemini-4-neon").0, "Balanced");
        assert_eq!(profile("gpt-4o-mini").0, "Fast");
        assert!(rating(
            &ProviderKind::Claude,
            "claude-sonnet-5-6",
            ReasoningEffort::Low
        )
        .contains("valid"));
        assert!(rating(
            &ProviderKind::AnthropicByok,
            "claude-sonnet-5-6",
            ReasoningEffort::Low
        )
        .contains("Untested"));
        assert!(rating(
            &ProviderKind::Antigravity,
            "gemini-4-neon",
            ReasoningEffort::Low
        )
        .contains("BUADive"));
        assert!(rating(
            &ProviderKind::Claude,
            "claude-fable-5-2",
            ReasoningEffort::Medium
        )
        .contains("Untested"));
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
