# Choosing a model and effort in Deep Dive

These measurements were taken on the preceding Hell Dive v5.0.0 build. Deep Dive v5.1.0 displays those reference measurements. The microphone and visual update has separate tests. The timing tables retain the app name used in the original experiments.

For quick commands, try **Haiku 5.5 Low**. For everyday work, **Sonnet 5.6 Medium** is a good starting point. If you already like your model, keep it. Selecting **Auto effort** only changes how much reasoning Hell Dive requests. It never changes your model.

[Planning trials](planning-trials.csv) · [Effort switches](effort-switch.csv) · [Parallel desktop timings](parallel.csv) · [Earlier full desktop tests](benchmarks.md)

## What Auto costs

In **Settings → Model**, leave Ultra-fast off. On supported Claude Code, Codex and Antigravity models, choose **Auto effort** to classify each command locally. Simple commands such as “Open Claude” use Low. Routine work uses Medium. Long, analytical, risky or multi-step tasks can use High. There is no extra model request for classification. Short prompts can still be misclassified. Choose a fixed effort to leave Auto. The separate stuck-task model override is inactive while Auto is on.

| Same model, repeated planning task | Same effort | Switched effort | Difference |
| --- | ---: | ---: | ---: |
| Claude Code · Sonnet 5.6 | 1.718 s | 3.958 s | +2.240 s |
| Codex · Terra 6.1 | 2.213 s | 2.165 s | −0.048 s |

Each row compares four repeated turns with four switches between Low and Medium in the app’s provider engine. Each group contains two turns per effort. All plans passed. We excluded the initial connection from both medians. Claude Code can restart its local process and replay recent context when the effort changes. Codex can keep the same thread. These timings do not establish whether a remote model loaded from scratch. Terra’s small difference is inconclusive.

## Parallel desktop comparison

**Hell Dive took 4.729 s at the median and BUADive took 4.814 s.** Hell Dive was 1.8% faster by these medians and finished first in 3 of 4 successful pairs. This small shared-machine test cannot establish a general speed advantage.

| Pair | Hell Dive | Original BUADive | Native checks passed (Hell Dive / BUADive) |
| --- | ---: | ---: | ---: |
| 1 | 4.634 s | 4.659 s | 0/3 and 0/3 |
| 2 | 4.571 s | 4.970 s | 0/3 and 0/3 |
| 3 | 4.823 s | 7.537 s | 1/3 and 0/3 |
| 4 | 7.726 s | 4.541 s | 1/3 and 0/3 |

The two Windows release executables ran at the same time with separate test windows, equivalent isolated configurations, Claude Sonnet 5.6 Low and Auto disabled. We alternated which process launched first. The reported agent time includes planning and operating the test window. It excludes the three preliminary native checks. A successful task had to submit “BUADive”, turn Turbo on and increment the counter once. The medians use only pairs where both agent tasks passed. Both programs shared the same computer, network and subscription, so scheduling, focus and service load may affect the result.

**Desktop checks need an isolated window.** The complete suites failed in parallel because preliminary control discovery or clicks failed, even though all eight AI tasks passed. When we ran each executable alone twice with the same test profiles, both passed all six native checks. This suggests interference between the concurrent windows. Earlier installer checks also saw three intermittent pointer failures, including one missed counter increment. All three checks passed after waiting for idle input. The public build includes a subsequent correction to two Gemini suitability descriptions. It leaves the measured execution path unchanged.

## Planning times for 17 accessible models

Windows x64, 1 January 2027. Cells show **seconds (valid plans / attempts)**. Times are medians of completed responses, including invalid plans. Timeouts count against validity. A dagger marks retry signals. Task fit is an estimate. The test measures one structured task and cannot rank general intelligence.

| Connection | Model | Off | Low | Medium | High | XHigh | Suggested use |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| Claude Code | `claude-haiku-5-5` | 1.29 (1/1) | 1.32 (3/3) | 2.11 (3/3) | 2.16 (1/1) | 1.96 (1/1) | Short commands and navigation |
| Claude Code | `claude-opus-5-5` | 2.95 (1/1) | 3.02 (3/3) | 2.84 (3/3) | 4.75 (1/1) | 5.12 (1/1) | Complex analysis and debugging |
| Claude Code | `claude-opus-5-6` | 2.02 (1/1) | 2.18 (3/3) | 2.27 (3/3) | 2.09 (1/1) | 2.36 (1/1) | Complex analysis and debugging |
| Claude Code | `claude-sonnet-4-6` | 2.47 (1/1) | 2.33 (3/3) | 2.58 (3/3) | 4.04 (1/1) | N/A | Everyday forms and editing |
| Claude Code | `claude-sonnet-5-5` | 1.98 (1/1) | 1.89 (3/3) † | 1.94 (3/3) † | 3.10 (1/1) | 2.74 (1/1) | Everyday forms and editing |
| Claude Code | `claude-sonnet-5-6` | 1.72 (1/1) | 1.85 (3/3) | 1.73 (3/3) | 1.70 (1/1) | 3.31 (1/1) | Everyday forms and editing |
| Codex | `gpt-5.6-luna` | — | 28.25 (2/3) † | 7.96 (2/3) † | 4.49 (1/1) | 5.32 (1/1) | Short commands and navigation |
| Codex | `gpt-6-astra` | — | 4.72 (3/3) † | 4.11 (3/3) † | Timeout | 38.70 (1/1) † | Complex analysis and debugging |
| Codex | `gpt-6-luna` | — | 3.77 (2/3) | 3.76 (2/3) | 4.51 (1/1) | 4.84 (1/1) | Short commands and navigation |
| Codex | `gpt-6-sol` | — | 3.66 (3/3) | 3.96 (3/3) | 4.28 (1/1) † | 4.13 (1/1) | Everyday forms and editing |
| Codex | `gpt-6.1-sol` | — | 3.66 (3/3) | 3.74 (3/3) | 3.76 (1/1) | 5.16 (1/1) | Everyday forms and editing |
| Codex | `gpt-6.1-terra` | — | 3.08 (3/3) | 3.09 (3/3) | 3.24 (1/1) | 2.93 (1/1) | Short commands and navigation |
| Codex | `gpt-6.2-astra` | — | 4.89 (3/3) | 4.59 (3/3) | 5.57 (1/1) | 4.55 (1/1) | Complex analysis and debugging |
| Codex | `gpt-6.2-sol` | — | 4.17 (3/3) | 4.28 (3/3) | 4.21 (1/1) | 3.96 (1/1) | Everyday forms and editing |
| Codex | `gpt-6.3-astra` | — | 4.55 (3/3) | 4.46 (3/3) | 4.92 (1/1) | 4.61 (1/1) | Complex analysis and debugging |
| Antigravity | `gemini-4-hydrogen` | — | 7.38 (1/1) | 4.26 (1/1) | 3.60 (1/1) | 4.60 (1/1) | Short commands and navigation |
| Antigravity | `gemini-helium` | — | 7.85 (1/1) | 5.16 (1/1) | 4.43 (1/1) | 6.07 (1/1) | Short commands and navigation |

- **Claude Code and Codex** used the same synthetic prompt and control IDs as [BUADive’s planning test](../crates/buadive-providers/tests/latency.rs). Valid plans typed the required text, clicked Submit, enabled Turbo, incremented the counter and finished in the expected order. The CLI tests checked the returned model ID. Claude Code started before timing. Codex used a warm app server and fresh thread per request. Some trials overlapped builds or other tests. Use small differences cautiously.
- **Free Antigravity** exposed Helium and Hydrogen through the signed-in CLI. Both are listed on [Google’s free plan](https://antigravity.google/pricing/). The account did not expose a plan name. Each model ran one request per level through the app. Low included connection setup. Subsequent requests changed effort in sequence. The requested model and effort were logged, without independent verification of Google’s internal routing. These single trials cannot establish that High is faster than Low.
- **Coverage** includes every version accessible through the three tested connections. Low and Medium normally have three trials for Claude Code and Codex. Other levels have one. Off on Claude requests Low with thinking disabled. A dash means Off was untested separately. Antigravity maps it to Low and Codex did not advertise it as an effort. Sonnet 4.6 does not offer XHigh here. Max and Ultra are outside the app’s effort menu.
- **Failures** include two invalid Luna 6 plans, one Luna 5.6 timeout at each of Low and Medium and one Astra 6 timeout at High. The CLI timeout was 45 seconds. Credit checks for Fable 5.1 and 5.2 stopped before inference. No paid upgrade was made.
- **App labels** use Fast up to 2.5 seconds, Moderate up to 4 seconds and Slower above 4 seconds. The picker shows a reference effort beside each time. Auto shows Medium as its reference. Off may show a labelled Low reference where Off was untested. The detailed card lists individual results. These are bundled measurements from one PC.

## Speech

**Settings → Voice → English only** locks Cohere Transcribe 2 Nano to English. Eight synthetic English commands matched apart from case. All tests used local GPU inference. **Roman Hinglish** uses multilingual Whisper Small with Hindi fixed as the source and converts the text locally to Roman letters. For example, “Chrome mein naya tab kholo” stays in Roman letters. The source lock limits language guessing. It cannot guarantee recognition accuracy or prevent every unexpected word.

In 15 synthetic recordings, all 66 partial and final transcript lines used Roman characters. **None of the seven synthetic mixed-language recordings matched exactly.** They used eSpeak NG and Piper Pratham. These tests cover the script conversion and highlight recognition errors. They cannot predict how a particular speaker will sound. Check mixed-language transcripts before relying on them.

## Untested connections and versions

Every row below is an assumption for that provider. A similar model on another connection may differ. Only the two explicitly credited rows include timings from the [original BUADive guide](https://github.com/AliSharjeell/BUADive/blob/v5.0.0/MODELS.md). Custom IDs and provider-specific additions outside this catalogue are untested. The app estimates their suitability from the model family.

| Connection | Model | Status | Assumption or original reference |
| --- | --- | --- | --- |
| Antigravity | `gemini-4-neon` | Untested | Moderate speed for screen interpretation. BUADive measured 4.45 s warm and 8.36 s cold at Low |
| Antigravity | `gemini-4-carbon` | Untested | Likely slower for deeper reasoning |
| Antigravity | `gemini-pro-orchestrator-neon` | Untested | Likely slower for deeper reasoning |
| Antigravity | `gemini-pro-orchestrator` | Untested | Likely slower for deeper reasoning |
| Antigravity | `claude-sonnet-5-6` | Untested | Likely moderate speed for everyday tasks |
| Antigravity | `claude-opus-5-6` | Untested | Likely slower for deeper reasoning |
| Antigravity | `claude-sonnet-5-5` | Untested | Likely moderate speed for everyday tasks |
| Antigravity | `claude-opus-5-5` | Untested | Likely slower for deeper reasoning |
| Claude Code | `claude-fable-5-2` | Untested | Likely slower for deeper reasoning. Needs extra credits |
| Claude Code | `claude-fable-5-1` | Untested | Likely slower for deeper reasoning. Needs extra credits |
| Cursor | `auto` | Untested | Variable speed depending on the chosen backend |
| Cursor | `sonnet-4.5` | Untested | Likely moderate speed for everyday tasks |
| OpenCode | `opencode/deepseek-v4.1-flash-free` | Untested | Likely quick for short commands. BUADive measured 2.11 s warm and 6.52 s cold at Low |
| OpenCode | `opencode-go/deepseek-v4.1-flash` | Untested | Likely quick for short commands |
| OpenCode | `opencode-go/deepseek-v4.1-flash-fast` | Untested | Likely quick for short commands |
| OpenCode | `opencode/big-pickle` | Untested | Likely moderate speed for everyday tasks |
| Grok | `grok-4.7` | Untested | Likely moderate speed for everyday tasks |
| Grok | `grok-4.6` | Untested | Likely moderate speed for everyday tasks |
| Kiro | `auto` | Untested | Variable speed depending on the chosen backend |
| Kiro | `claude-haiku-4.5` | Untested | Likely quick for short commands |
| Pi | `default` | Untested | Variable speed depending on the chosen backend |
| OpenAI API | `gpt-5.4-mini` | Untested | Likely quick for short commands |
| OpenAI API | `gpt-5.4` | Untested | Likely moderate speed for everyday tasks |
| OpenAI API | `gpt-4.1-mini` | Untested | Likely quick for short commands |
| OpenAI API | `gpt-4.1` | Untested | Likely moderate speed for everyday tasks |
| OpenAI API | `gpt-4o-mini` | Untested | Likely quick for short commands |
| Anthropic API | `claude-opus-5-6` | Untested | Likely slower for deeper reasoning |
| Anthropic API | `claude-sonnet-5-6` | Untested | Likely moderate speed for everyday tasks |
| Anthropic API | `claude-fable-5-2` | Untested | Likely slower for deeper reasoning |
| Anthropic API | `claude-haiku-5-5` | Untested | Likely quick for short commands |
| Anthropic API | `claude-opus-5-5` | Untested | Likely slower for deeper reasoning |
| Anthropic API | `claude-sonnet-5-5` | Untested | Likely moderate speed for everyday tasks |
| Anthropic API | `claude-sonnet-4-6` | Untested | Likely moderate speed for everyday tasks |
| Freebuff | `google/gemini-3.1-flash-lite` | Untested | Likely quick for short commands |
| Gemini API | `gemini-3.5-flash-lite` | Untested | Likely quick for short commands |
| Gemini API | `gemini-helium` | Untested | Likely quick for short commands |
| Gemini API | `gemini-3.8-flash` | Untested | Likely quick for short commands |
| Gemini API | `gemini-4-neon` | Untested | Moderate speed for screen interpretation |
| Gemini API | `gemini-4-carbon` | Untested | Likely slower for deeper reasoning |

To repeat the desktop trial, use the [sandbox instructions](benchmarks.md#repeat-the-checks). For the effort experiment, run `cargo test --locked -p buadive-providers --test latency effort_switch_latency -- --ignored --nocapture`. This uses provider quota. Set `DIVE_BENCH_PROVIDER` to `claude`, `codex` or `antigravity` to limit it to one connection.
