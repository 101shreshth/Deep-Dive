# Live screen understanding

Research and local measurements from 1 January 2027. Nothing here is part of the app yet.

## Three different things

| | What happens | Examples |
| --- | --- | --- |
| Live understanding | A model keeps a current picture of the screen and can answer without a new capture | Gemini Live, a local vision model that keeps its context |
| Remote desktop | Video goes to a person. No model looks at it | IamSAL (H.264 to a phone), kcordoc (720p JPEG to an iPhone) |
| Repeated screenshots | Separate pictures are sent one at a time | Deep Dive today, nelkk1990 (one MiniCPM-o session per frame, about one a second) |

Claude Code, Codex and Antigravity subscriptions accept text and still images here, not a video stream. Gemini Live takes up to one picture a second and needs a Gemini API key. There is a limited free tier and a paid one. At 258 tokens a picture, an hour is about 929,000 input tokens (calculated).

## How each method works

The same example runs through all of them. You are checking out in a shop, a red "Card expired" message flashes up and disappears, and you ask "what did that say?"

### 1. Gemini Live

1. **Capture:** the app shrinks the screen to 768 × 768 and sends one picture a second, together with your microphone audio.
2. **Processing:** everything goes over one open connection to Google. A single model hears you and sees the pictures, and keeps both in its working memory.
3. **Answering:** it starts speaking by itself when you stop talking. You can interrupt it. There is no separate speech recognition or read-aloud step, which is why it feels natural.
4. **What leaves the PC:** the whole shared screen, every second, whether or not you ask anything.
5. **Limits:** something that appears for less than a second can fall between two pictures. Small text can be lost when a 2560 × 1440 screen is shrunk. A connection lasts about an hour. A session with video ends after two minutes unless older content is compressed. It answers and can request tools, but Deep Dive would still do the clicking.

**In the example:** it sees the message if it stayed up for about a second and was readable at the smaller size.

**Cost:** `gemini-live-1` costs $0.005 a minute for listening, about $0.015 a minute for the screen and $0.018 a minute for speech (1 January 2027). An hour of sharing with ten minutes of replies is about $1.40 (calculated). Google also charges for earlier context again on every turn. With 30 questions an hour that adds up to about $0.60 with a short memory and $3.60 with a long one, or much less if the cache discount applies (estimates). The free tier allows 20 requests a day and its data may be used to improve Google's products.

### 2. A local vision model

1. **Capture:** Windows Graphics Capture hands over a picture when the window changes.
2. **Processing:** a vision model on your graphics card turns the picture into a description or answers a question about it. To be truly live it must keep its memory between pictures. Starting again for each one, as nelkk1990 does, is only fast screenshots.
3. **Answering:** the small model answers directly, or its description goes to your chosen model.
4. **What leaves the PC:** nothing for a direct answer. Otherwise a short description.
5. **Limits:** it shares 8 GB of graphics memory with the speech model. What fits is small, and small models misread dense screens and misplace buttons. The graphics card works whenever the screen changes.

**In the example:** it probably notices a red message. Whether it reads the words correctly depends on the model, and this has not been measured here.

### 3. Remote desktop forks (IamSAL, kcordoc)

1. **Capture:** IamSAL takes each changed frame from Windows and compresses it into H.264 video on the graphics card. kcordoc sends 720p JPEG pictures when the screen changes.
2. **Processing:** the video goes to your phone over your own network, where you watch it and tap.
3. **Answering:** it doesn't. No model sees the video. Asking a question still takes a normal screenshot.
4. **What leaves the PC:** video to your own phone only.

**In the example:** you would see the message on your phone. The assistant would not.

### 4. The screen journal

1. **Notice:** Windows reports which rectangle of the active window changed. Nothing runs while the screen is still.
2. **Settle:** it waits about 0.2 seconds for the change to finish, and 1.2 seconds at most, so it does not read half-drawn text. Small repeating animations such as spinners are ignored.
3. **Read:** Windows' own text recognition reads only that rectangle, usually in a few milliseconds. UI Automation adds what the thing is, such as a button or an error message, in apps that support it.
4. **Remember:** one line goes into a short list in memory, for example `14:32:07 Shop checkout · new message: "Card expired"`. The pointer position and the last click are noted too, so "this" and "that" can be matched to something. Old lines drop off. Pictures are not written to disk.
5. **Answer:** when you ask, the last relevant lines go to your chosen model with your question. If the text is not enough, as with a chart or photo, one picture goes too.
6. **What leaves the PC:** nothing until you ask or start a task. Then a few lines of text, and sometimes one picture.

**Limits:** it understands text and controls, not motion, video or images. Text recognition makes mistakes in small, stylised or low-contrast text. Replies take about two seconds because your subscription's model still has to be asked.

**In the example:** the line is in the journal, so it can answer after the message is gone. In the test below a fresh screenshot could not.

Steps 1 to 3 and the list itself were tested in the prototype. UI Automation names, pointer matching and choosing when to send a picture are design, not yet built.

### Side by side

| | Gemini Live | Local vision model | Remote desktop | Screen journal |
| --- | --- | --- | --- | --- |
| Sees the screen without being asked | Yes, once a second | Yes, on change | No model looks | Yes, on change |
| Remembers what disappeared | Yes, within the session | If it keeps its memory | No | Yes, as text |
| Reads small text | Limited by shrinking | Weak at sizes that fit | Not applicable | Strong |
| Understands pictures and video | Best | Basic | Not applicable | Only from a picture sent on request |
| Works with no internet | No | Yes | On your own network | The journal yes, the answer no |
| Extra cost | Limited free tier, then about $1.40 an hour or more | None | None | None beyond normal use of your subscription |

Ratings in this table are judgements from the research, except the measurements listed below.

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

[Gemini prices](https://aistudio.google.com/docs/pricing) · [Gemini Live 1](https://aistudio.google.com/docs/models/gemini-live-1) · [Live sessions](https://aistudio.google.com/docs/live-api/session-management) · [Live billing](https://aistudio.google.com/docs/live-api/best-practices) · [Gemini Live limits](https://firebase.google.com/docs/ai-logic/live-api/limits-and-specs) · [Gemini Live tokens](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/provisioned-throughput/live-api) · [Desktop Duplication](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/desktop-duplication-api) · [IamSAL](https://github.com/IamSAL/BUADive) · [kcordoc](https://github.com/kcordoc/BUADive) · [nelkk1990](https://github.com/nelkk1990/BUADive)
