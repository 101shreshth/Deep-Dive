# Deep Dive release history

## [v6.5.0](https://github.com/101shreshth/Deep-Dive/releases/tag/v6.5.0) · 2 January 2027

Shortcut and **Hold to talk**:

- The first word is no longer lost when you start speaking just before you press the shortcut, and the last word is kept when you let go early.
- Pressing again right after letting go works. The second press used to be dropped while the first sentence was still being worked out.
- Letting go of Alt or Shift first no longer ends the recording. Only the main key counts.
- A quick tap now keeps listening until you tap again. It used to open and close the microphone before you could speak.
- If another app has the shortcut when Deep Dive starts, Deep Dive keeps trying and says so in the pill. It used to give up silently.

Knowing when you are talking to it:

- "Hey Dive" listens for one request and then waits for "Hey Dive" again. It no longer stays open and answers whatever is said next. On its own, it waits ten seconds for the request.
- While the microphone is left open, the model checks whether a remark was meant for it and stays quiet if not. The pill says "Ignored: not meant for me", and the remark isn't kept in Recent. Plain commands such as "Open my calendar" start as quickly as before.
- During a task, talk that isn't a request or a correction no longer disturbs the task.
- Anything you say while holding the shortcut or after "Hey Dive" is always taken as meant for Deep Dive.
- Short questions and answers such as "What is this?", "Yes" and "Do it" are no longer dropped as filler.

Settings that did not do what they said:

- **Bypass action permissions**: turning it off now also counts for the task that is running. That task used to carry on without asking.
- "Bypass all" in the permission box and the view picked on the pill are no longer undone by the next change in Settings.
- **Context speech correction** works at once. It used to need a restart.
- Turning **Ultra-fast** off brings back your effort level, and turns off Codex Fast, which uses more credits. It used to leave the effort on Low and Codex Fast on.
- **Clear memory** also deletes the log of the last task.
- **Check network** works while **Track network health** is off, and turning tracking off clears its warning.
- **Start with Windows** shows what Windows really has, even if the entry was removed somewhere else.
- Removed **Mouse override**, which did nothing. Press Stop or Escape to cancel. The OneJev download is no longer offered on Windows, where nothing uses it.
- Clearer texts for the notch views, **Listen on startup**, freeing memory and the agent cursor.

## [v6.4.1](https://github.com/101shreshth/Deep-Dive/releases/tag/v6.4.1) · 2 January 2027

- When **Filter other voices** ignores what you said, the pill now says "Ignored: didn't sound like you" and shows the words. They used to appear on screen and then vanish, as if Deep Dive had heard you and done nothing. "Hey Dive" says so too.
- The message has a **Turn off filter** button. It works at once, without loading the speech model again.

## [v6.4.0](https://github.com/101shreshth/Deep-Dive/releases/tag/v6.4.0) · 2 January 2027

Faster tasks:

- Deep Dive looks at your window even while its own pill holds the keyboard. Some tasks used to start by seeing only the pill, so the model planned blind. The pill also gives the keyboard back when a task starts.
- Opening a page waits for the page itself instead of handing the model an empty tab, which cost a whole extra turn just to say "wait". Opening one also stops waiting as soon as the browser reacts.
- With **Keep my mouse free** on, buttons that only offer a basic press are now pressed, or opened with Enter, instead of being refused.
- Google Keep's button in Drive, Docs and Gmail is no longer taken for a Downloads popup that stops the plan.
- Repeating a sentence that was misheard by one word, such as "Open my recipe list" and then "Open my receipt list", replaces the first task. The first used to be paused and resumed afterwards.

Models and benchmarks:

- The times beside each model and effort come from the whole-loop benchmark. Your own results are shown first, then the developer's. Settings with no result say "no time yet".
- The effort picker offers Low, Medium and High. Model lists start at GPT 6 and Claude 5. A model or effort you already use stays available, and **Model identifier** still accepts any model.
- The Benchmark page says when a plan has reached its limit and when it resets. Refused runs no longer count as the model's failures, and the rest of that plan's runs are skipped. A model that needs paid credits is skipped on its own.
- Tasks now recognise Claude's "You've hit your 5-hour limit" and similar notices, and show the limit and its reset time. They used to end with "returned two unreadable plans" after a second, pointless try.

## [v6.3.0](https://github.com/101shreshth/Deep-Dive/releases/tag/v6.3.0) · 1 January 2027

- **Settings → Updates** now updates Deep Dive in one click. It downloads the new version from GitHub, checks it against GitHub's SHA-256 and restarts into it. Opening the page looks for a new version by itself. A running task is never cut off.
- New **Benchmark** page. It times the whole loop, from the end of your request until the task is done, and shows where the time goes: hearing you, getting ready, waiting for the model, acting and checking the screen. Compare any of your models and efforts on the same small task, with a live timer and a table you can copy.
- The Benchmark page also shows how long your own tasks take. Only times are saved, never what you asked.
- The taskbar shows the new logo. Windows kept its saved copy of the old one.
- **Settings → Voice** has a place for your own names for Deep Dive, for use before saved-task commands. They stay in your settings on your PC.
- New installations start with faster choices: Claude Sonnet 5.6 at Medium effort, "Hey Dive" standby, English speech on the graphics card, live word steering and isolated command-line sessions. Existing settings don't change, and consequential actions still ask first.
- Speech falls back to the processor when the graphics card can't run it.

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
