# Dive-Vision 0.8B v3 training log

Record observations, experiments and decisions here. Keep user traces, screenshots, account details, launcher keys and benchmark answers out of the repository.

## 2026-12-31 · Starting point

The [published v2.5 metrics](https://huggingface.co/alisharjeell/dive-vision-0.8b-gguf/blob/08b515f82767d32fde8d02672fb1822b109b6902/vision_metrics.json) are the reference. No v3 checkpoint has been trained. These scores describe specific sample sets. Remeasure BF16 and the shipped Q4_K_M + Q8_0 projector together on identical inputs before attributing any gain to training.

| Mode | n | v2.5 | Decision |
|---|---:|---:|---|
| Two-frame stream | 160 | 85.62% | Recover the reported v1 92.50% while measuring early actions separately. |
| DOM reflex | 160 | 96.25% | Investigate the drop from reported v1 99.38%. Retain DOM replay during visual training. Raw syntax was 98.12%. Measure grammar-constrained decoding separately. |
| Live Eyes | 160 | 92.50% | Schema pass was 93.13%. Check facts about the right row and distinguish pending from complete. |
| OneJev | 160 | 100% | Preserve voice and visual blocker examples. Extend to unseen corrections. |
| Full frame | 160 | 63.75% | Strict hit was 58.13%. Include adjacent small controls and overlays. |
| Native crop | 160 | 75.62% | Strict hit was 74.38%. Measure crop selection errors separately. |
| Actual two-stage pipeline | 120 | 54.17% → 53.33% | Stage two lost one hit overall. Compare paired gains and losses before enabling automatic refinement. Strict hit improved from 49.17% to 52.50%. |
| ScreenSpot desktop/web | 150 | 90.67% | Keep frozen and separate from live task claims. |

## Evidence and ownership

- **Early action.** In a Terra Low / Ultra-fast trial the evaluator reported a cue played too early after 9.5 seconds. The action trace was unavailable. The reason for that particular click remains unknown. Independently, the executor allowed an unmet wait to release a batch. Commits 354f4b0 and 5c53985 add a timeout fence and exact status matching. Exact text still needs a trustworthy, unique status in the correct context.
- **Repeated form.** The interrupted second trial repeatedly opened and rebuilt a form after dismissing it. New control IDs and visible changes obscured the loop. Commit 5cd79e1 gives the planner a repeated-route warning. It does not prove that two similar records are identical. Keep record identity, constraints, committed actions and deadlines in the harness. Train the observer to identify missing fields and confirmation evidence.
- **Runtime gap.** At f0d09f8 the Rust tree defines infer_stream_ril in crates/buadive-providers/src/onejev.rs with no Rust call site. Do not blame the stream head for the live failures. Start with shadow inference on timestamped frame pairs. Log frame age, window identity, inference queue time, decision, veto and visible effect. Reject stale pairs after focus or goal changes. Keep pending observations distinct from speech no-ops. Never let a prediction authorize an irreversible action by itself.

## Experiment 01 · Detect transitions without firing early

**Status** · Dataset and scorer tested locally. Checkpoint evaluation pending.

[Realtime-Bench](https://github.com/RealtimeAgents/Realtime-Bench) motivates the timing problem. Use independent scenes, names, geometry and prompts. Keep arena assets, task IDs, selectors, evaluator state and answer sequences out of training and runtime rules.

Run from the repo root with Pillow 10.1 or newer. Use the existing training environment for the full builder. Choose a fresh output directory to avoid cached v2 data.

```sh
python -B training/dive_vision/test_temporal_pairs.py
python training/dive_vision/build_vision_dataset.py --out-dir ./data-v3-signal --seed 42 --signal-groups 200
```

The optional flag adds 1,200 train and 120 held-out stream rows. Default builds add zero. The test alone generates 240 temporary examples. A group covers a rise, steady state, unrelated change, reversal, simultaneous change and swap. Two pairs share a final image but have opposite labels. Validation moves the buttons and changes the vocabulary. All siblings stay together. The trainer reports temporal_signals separately from the legacy stream sample. Count false releases over negatives and hits over positives. Report invalid outputs, misses and wrong targets alongside exact match. A result of zero false releases on 60 negatives is preliminary.

1. Evaluate v2.5 on the new split first. Compare equal training budgets with and without paired examples, keeping the original validation order. Record seed, data hash, projector freeze policy and quantization. Include a frozen-vision control to isolate interference with DOM and motion.
2. Extend to unseen layouts, clocks, jitter, compression, repeated labels, occlusion, partial speech and missing frames. Add targeted DOM pairs and Live Eyes descriptions for editable vs confirmed values. Hold out entire scene families and source sessions. Use a separate final test set after tuning.
3. Replay on CPU and integrated GPU. Measure p50/p95 cue-to-effect, first eligible frame to action, premature and duplicate actions, successful waits and missed deadlines. Compare the same planner with the observer disabled, shadow-only and enabled. Never infer desktop speed from a parser test.
4. Proposed promotion gate · No premature or duplicate actions on the fixed safety suite, better timely completion than v2.5, no material regression across existing modes, and no p95 slowdown on matched hardware. Publish counts and uncertainty, including failed attempts.

## Entry template

Date and commit · hypothesis · evidence and affected component · dataset revision and held-out families · model and projector hashes · inference settings and hardware · sample counts and error breakdown · latency distribution · decision and next test.
