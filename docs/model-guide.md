# Choosing a model and effort in Deep Dive

**Settings → Model** shows how long one small task takes beside each model and effort, from the end of the request until it is done. Your own Benchmark results come first, then the [developer's times](benchmarks.md).

- **Quickest for short commands:** GPT-6.1 Terra at Low, 3.6 s.
- **A balance of speed and ability:** GPT-6.3 Astra at High, 5.4 s, or Claude Sonnet 5.6 at Medium, 5.6 s.

The lists start at GPT 6 and Claude 5, with Low, Medium and High. **Model identifier** accepts any other model your provider offers. Selecting **Auto effort** only changes how much reasoning Deep Dive requests. It never changes your model.

[Effort switches](effort-switch.csv) · [Parallel desktop timings](parallel.csv) · [Whole-loop benchmarks](benchmarks.md)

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

## Speech

**Settings → Voice → English only** locks Cohere Transcribe 2 Nano to English. Eight synthetic English commands matched apart from case. All tests used local GPU inference. **Roman Hinglish** uses multilingual Whisper Small with Hindi fixed as the source and converts the text locally to Roman letters. For example, “Chrome mein naya tab kholo” stays in Roman letters. The source lock limits language guessing. It cannot guarantee recognition accuracy or prevent every unexpected word.

In 15 synthetic recordings, all 66 partial and final transcript lines used Roman characters. **None of the seven synthetic mixed-language recordings matched exactly.** They used eSpeak NG and Piper Pratham. These tests cover the script conversion and highlight recognition errors. They cannot predict how a particular speaker will sound. Check mixed-language transcripts before relying on them.

## Repeat the checks

To repeat the desktop trial, use the [sandbox instructions](benchmarks.md#repeat-the-checks). For the effort experiment, run `cargo test --locked -p buadive-providers --test latency effort_switch_latency -- --ignored --nocapture`. This uses provider quota. Set `DIVE_BENCH_PROVIDER` to `claude`, `codex` or `antigravity` to limit it to one connection.
