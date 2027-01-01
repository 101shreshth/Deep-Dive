# Deep Dive release history

## [v6.2.0](https://github.com/101shreshth/Deep-Dive/releases/tag/v6.2.0) · 1 January 2027

- Muting no longer interrupts the current task. Words from a sentence you hadn't finished are taken back, even if the assistant had already started acting on them, and the task, its queue and the conversation continue.
- The microphone stays muted until you unmute it. Confirmation cards, Dive Lens, settings changes and read-aloud no longer open it.
- The mic button keeps its place when Stop appears. A muted mic is amber and crossed out, and the pill says "Muted" while it works.
- Unmuting keeps the words you say while the speech model loads.
- Fixed "Hey Dive" and the held shortcut, which v6.1.0 ignored.
- "Hey Dive" also works when it is misheard as "Hey Dave", "Hey Dove" or something similar. Small talk such as "Hey Dave, how are you?" is ignored.
- Saying only "Hey Dive" while the microphone is already on no longer starts a task.
- Saying "Please stop listening" only mutes. It used to cancel the task too, because "Please stop" was heard first.
- "Hey Dive, stop" cancels the task on Windows.
- Spoken corrections such as "Actually, use Chrome" and "Wait, make it shorter" now change the running task. They used to end it as "Paused and held".
- New pixel art. The home and setup screens open on great waves and mountains under a coral sky, with light shafts and sea life in the water below. The sea moves gently while the window is in front, and holds still if Windows animations are off.
- New round logo after Hokusai's *The Great Wave off Kanagawa*, pixel lettering for headings, and square controls in the logo's navy, foam and coral.
- **Settings → Updates** shows your version and its patch notes. **Check now** looks on GitHub for a newer one.

## [v6.1.0](https://github.com/101shreshth/Deep-Dive/releases/tag/v6.1.0) · 1 January 2027

- Merged [BUADive 6.0.1](https://github.com/AliSharjeell/BUADive/releases/tag/v6.0.1), including typed commands in the expanded compact notch, bottom placement and speech-only visibility.
- Renamed the Windows app to Deep Dive and moved development to a [GitHub fork of BUADive](https://github.com/101shreshth/Deep-Dive).
- Added an ocean pixel-art scene, wave icon, pixel controls, navy panels and sea-glass accents.
- Fixed the pill microphone in both layouts. The mic mutes speech without cancelling the current task. The square Stop button cancels the task. A muted capture discards unfinished audio.
- Separated the sidebar microphone from its shortcut editor and added a microphone button to Voice settings.
- Preserved existing settings, saved tasks, positions and voice files. Quit any old copy before starting Deep Dive.
- Kept optional automatic effort, model timings, English-only speech and experimental Roman Hinglish. See the [measurement limits](docs/model-guide.md#speech) before using mixed speech.

## [Hell Dive v5.0.0](https://github.com/101shreshth/Hell-Dive/releases/tag/hell-dive-v5.0.0) · 1 January 2027

First public Windows installer. Added saved tasks, movable replies, native app shortcuts, effort selection, model benchmarks and voice options to [BUADive v5.0.0](https://github.com/AliSharjeell/BUADive/releases/tag/v5.0.0). The earlier repository preserves the original download and source history.
