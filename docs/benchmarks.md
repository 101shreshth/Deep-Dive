# Deep Dive benchmark archive

Since v6.3.0 the app has a **Benchmark** page that times the whole loop on your own PC and splits it into stages. Use it for current results. Each run starts when the task is given to the app and ends when the agent reports it done. The test window must then hold exactly the requested text, counter and toggle. Models take turns, and the table ranks their median passed run. From v6.3.1, if a plan reaches its limit, its remaining runs are skipped and not counted, and the page says when it resets.

The measurements below come from the Hell Dive v5.0.0 build before the Deep Dive rename.

**[See the 17-model comparison, effort switching, speech checks and head-to-head results](model-guide.md)**. The earlier six-model run below includes full desktop timings and supplies the first 36 planning trials of the expanded comparison.

Measured on one Windows x64 PC on 1 January 2027. [All individual timings](benchmarks.csv) · [Original BUADive model guide](../MODELS.md)

## Six models at two effort levels

Each row shows the median of three planning trials and a separate timed attempt in a real Windows test window. Times are in milliseconds. Lower is faster. The models received the same small task to enter “BUADive”, submit it, enable Turbo and increment a counter once.

| Model | Effort | Median plan | Valid plans | Full task | Result | Agent steps |
| --- | --- | ---: | ---: | ---: | --- | ---: |
| claude-sonnet-5-6 | low | 1847 | 3/3 | 4655 | PASS | 1 |
| claude-opus-5-6 | medium | 2274 | 3/3 | 5003 | PASS | 1 |
| claude-opus-5-6 | low | 2176 | 3/3 | 5317 | PASS | 1 |
| claude-haiku-5-5 | medium | 2113 | 3/3 | 5983 | PASS | 1 |
| gpt-6.1-terra | low | 3082 | 3/3 | 6167 | PASS | 1 |
| claude-haiku-5-5 | low | 1321 | 3/3 | 6394 | PASS | 1 |
| claude-sonnet-5-6 | medium | 1733 | 3/3 | 6511 | PASS | 2 |
| gpt-6.2-sol | low | 4169 | 3/3 | 7241 | PASS | 1 |
| gpt-6.3-astra | low | 4555 | 3/3 | 7491 | PASS | 1 |
| gpt-6.3-astra | medium | 4456 | 3/3 | 8747 | PASS | 1 |
| gpt-6.1-terra | medium | 3091 | 3/3 | 12481 | PASS | 5 |
| gpt-6.2-sol | medium | 4283 | 3/3 | 14557 | PASS | 5 |

**How to read this** — A fast plan can still take longer to complete on screen. The full task includes provider startup, desktop inspection and execution. The agent can group several actions into a step. A single end-to-end trial per setting cannot establish a reliable ranking for general desktop use. Provider load, network latency, subscriptions, CLI versions, warm-up and other activity all affect results. Local compilation overlapped part of the planning run. These are measurements from this machine, with no claim of a universal speed-up.

## Method

- **Planning** — A local CLI harness used the [upstream latency test's prompt and mock control IDs](../crates/buadive-providers/tests/latency.rs). It rotated the twelve model and effort pairs across three passes, reversing the middle pass. It warmed the Codex app server and started a fresh ephemeral thread per request. For Claude Code it started a fresh process and waited 2.5 seconds before timing the prompt. These different startup paths make cross-provider comparisons approximate. No desktop tools ran during this stage.
- **Validation** — A valid plan requested type, click, toggle, click and done in that order, targeted the four expected controls and typed the expected text. The harness checked the reported model ID and logged retry signals. The CSV contains the three timings for each row.
- **Full task** — Each pair ran once through the release executable's sandbox suite. The pass check includes the submitted text, counter value and toggle state. The three native checks cover discovery, interaction and a targeted click without moving the pointer. The CSV separates native checks from agent results. No real files or personal tasks are required.
- **Saved tasks** — In the locally configured release, 100,000 checks of a normal command averaged 0.63 microseconds per combined prefix and final-command check. This measures only the local recogniser. The library is read when requested, and its contents are excluded from ordinary prompts.

## Repeat the checks

Run the [build instructions](maintenance.md) first. The model tests need signed-in accounts and consume provider quota. The sandbox opens a test window, so let the run finish before working in that window. The examples below run the native checks, then one full test for each provider. Substitute a model ID from the table and `low` or `medium` to measure another pair.

```powershell
$exe = ".\target\release\buadive.exe"
& $exe test-suite --mode native
& $exe test-suite --mode sandbox --provider claude --model claude-sonnet-5-6 --effort medium
& $exe test-suite --mode sandbox --provider codex --model gpt-6.1-terra --effort low
cargo test --locked --release -p buadive-core --lib measure_ordinary_command -- --ignored --nocapture
```

The original Rust planning test has its own provider list and timing protocol. It will give different results from this six-model CLI comparison. Check model access before running it.
