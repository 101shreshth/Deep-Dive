# Live screen understanding

Research and local measurements from 1 January 2027. Nothing here is part of the app yet.

## Three different things

| | What happens | Examples |
| --- | --- | --- |
| Live understanding | A model keeps a current picture of the screen and can answer without a new capture | Gemini Live, a local vision model that keeps its context |
| Remote desktop | Video goes to a person. No model looks at it | IamSAL (H.264 to a phone), kcordoc (720p JPEG to an iPhone) |
| Repeated screenshots | Separate pictures are sent one at a time | Deep Dive today, nelkk1990 (one MiniCPM-o session per frame, about one a second) |

Claude Code, Codex and Antigravity subscriptions accept text and still images here, not a video stream. Gemini Live takes one 768 × 768 frame a second and needs a paid API. At 258 tokens a frame, an hour is about 929,000 input tokens (calculated).

## Recommendation: a local screen journal

1. Windows Graphics Capture reports which parts of the active window changed.
2. When a change settles, Windows' built-in text recognition reads only that part.
3. New text, the active window, UI Automation names, and the pointer position go into a short journal in memory.
4. A question or task sends the relevant journal lines to the selected model, plus one picture only if the text is not enough.

It needs no download, subscription or graphics memory. It should be off by default, skip excluded and private windows, show when it is on, and never write pictures to disk. A small local vision model can be added later for pictures and video. Replies would still take about two seconds, unlike the native speech and video of Gemini Live.

## Measured

Windows 11, i7-11800H, RTX 3070 Laptop (8 GB). A 900 × 560 test window, 12 changes of each kind. CPU is milliseconds of processor time per second.

| Change detection | CPU idle | CPU with a spinner | One line of text | Popup | Scrolled list |
| --- | ---: | ---: | --- | --- | --- |
| Current method, every 250 ms | 38.9 | 109.1 | 6/12 | 12/12, 102 ms | 12/12, 102 ms |
| Current method, every 33 ms | 136.2 | 203.0 | 0/12 | 12/12, 53 ms | 12/12, 51 ms |
| Desktop Duplication | 58.4 | 114.4 | 12/12, 8 ms | 12/12, 9 ms | 12/12, 8 ms |
| **Windows Graphics Capture** | **0.0** | **67.5** | **12/12, 14 ms** | **12/12, 15 ms** | **12/12, 13 ms** |

Times are medians. The CPU figures include drawing the test window. The idle figure for Windows Graphics Capture was 7.8 in an earlier run.

| Built-in text recognition | Median time | Words right |
| --- | ---: | ---: |
| Full 2560 × 1440 window | 73 ms | 181/182 |
| 1280 × 720 window | 41 ms | 168/169 |
| One changed line | 3.5 ms | 13/13 |
| Popup | 1.9 ms | 3/3 |

This was clean rendered text in English and Roman Hinglish. Real apps with small, low-contrast or stylised text will do worse.

**Prototype, 20 seconds, 10 scripted changes:** 10 local reads (27 and 33 ms median in two runs), about 9 and 17 ms of CPU per second above drawing, about 1,200 characters of journal. All new text was logged about 0.3 seconds after it appeared, including a line that changed while a spinner was running. The popup closing was not logged, and some words at the edge of a changed area were cut off.

**One question about a popup that had already closed,** two tries each with Claude Sonnet 5.6 at low effort:

| Sent | Time | Input tokens | Right |
| --- | ---: | ---: | --- |
| Journal text | 1.95–2.02 s | 1,009 | 2/2 |
| A fresh screenshot | 2.18–2.68 s | 1,946 | 0/2 |

Two tries cannot establish a speed difference. The screenshot failed because the popup was no longer on screen.

## Not measured

- Local vision models. The app's own 0.8B pack is a 620 MiB download. With the speech model loaded, about 2.85 GB of graphics memory was free. By estimate 0.8B fits, 2B is tight and 4B does not fit.
- Real apps, games, video, protected windows and several hours of use.
- Battery use.

## Repeat the measurements

Run these in `docs/live-screen-bench`. A small test window opens. Nothing is saved or sent.

```powershell
cargo run --release
```

Add `-- pipe` to run only the 20-second prototype.

## Sources

[Gemini Live limits](https://firebase.google.com/docs/ai-logic/live-api/limits-and-specs) · [Gemini Live tokens](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/provisioned-throughput/live-api) · [Desktop Duplication](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/desktop-duplication-api) · [IamSAL](https://github.com/IamSAL/BUADive) · [kcordoc](https://github.com/kcordoc/BUADive) · [nelkk1990](https://github.com/nelkk1990/BUADive)
