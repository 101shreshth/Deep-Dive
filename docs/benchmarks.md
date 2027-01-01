# Deep Dive benchmarks

The app's **Benchmark** page times the whole loop on your own PC and splits it into stages. Each run starts when the task is given to the app and ends when the agent reports it done. The test window must then hold exactly the requested text, counter and toggle. Models take turns, and the table ranks their median passed run. If a plan reaches its limit, its remaining runs are skipped and not counted, and the page says when it resets.

**Settings → Model** shows these times beside each model and effort. Your own results come first, then the ones below.

## Whole-loop times

One Windows x64 PC, 1 January 2027, version 6.3.0. Each cell is the median of five passed runs, or three for Claude Sonnet 5.6. Lower is faster.

| Model | Low | Medium | High |
| --- | ---: | ---: | ---: |
| GPT-6.1 Terra | 3.6 s | 4.5 s | 9.4 s |
| GPT-6.2 Sol | 4.9 s | 13.0 s | 13.2 s |
| GPT-6.3 Astra | 6.4 s | 6.6 s | 5.4 s |
| Claude Sonnet 5.6 | no time yet | 5.6 s | no time yet |

The other Claude settings have no time because the plan reached its limit before they could run. [The same numbers as a table file](loop-times.csv), which also has Gemini Helium.

**How to read this**: about nine tenths of each run is waiting for the model. The task is small, so the times say how quickly a model gets through simple steps, not how well it handles hard ones. Provider load, your network and your plan all change the result, and five runs can't settle small differences. GPT-6.3 Astra's High being faster than its Low is one of those.

## Repeat the checks

Run the [build instructions](maintenance.md) first. The model tests need signed-in accounts and consume provider quota. The sandbox opens a test window, so let the run finish before working in that window. The examples below run the native checks, then one full test for each provider. Substitute a model ID and `low`, `medium` or `high` to measure another pair.

```powershell
$exe = ".\target\release\buadive.exe"
& $exe test-suite --mode native
& $exe test-suite --mode sandbox --provider claude --model claude-sonnet-5-6 --effort medium
& $exe test-suite --mode sandbox --provider codex --model gpt-6.1-terra --effort low
cargo test --locked --release -p buadive-core --lib measure_ordinary_command -- --ignored --nocapture
```

The original Rust planning test has its own provider list and timing protocol. It measures planning only, so its times are shorter. Check model access before running it.
