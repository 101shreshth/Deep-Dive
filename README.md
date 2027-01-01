<p align="center"><img src="assets/logo.png" width="112" alt="Deep Dive logo: a pixel-art great wave in a coral circle"></p>
<h1 align="center">Deep Dive for Windows</h1>
<p align="center">Say it or type it, and Deep Dive does it on your PC.</p>

![Deep Dive home: a pixel-art great wave over an ocean scene with a box for voice or text commands](assets/app-home.png)

[BUADive](https://github.com/AliSharjeell/BUADive) is a desktop assistant by [Ali Sharjeel](https://github.com/AliSharjeell) and contributors that lets you speak or type instructions to an AI that can see and operate your computer. **Deep Dive** builds on [BUADive v6.0.1](https://github.com/AliSharjeell/BUADive/releases/tag/v6.0.1) for Windows. It adds reusable voice and text tasks, a smaller movable pill, on-screen replies you can pin anywhere, and shortcuts that open the ChatGPT and Claude desktop apps. It shows model timings and can adjust reasoning effort while keeping your model fixed. You can choose English-only speech or experimental Roman Hinglish. It times every task from the end of your request to the finished result and updates itself in one click. It adds an ocean pixel-art interface, a wave icon and a dedicated mic button that mutes without stopping the active task. It also simplifies GPU controls and keeps its own settings and releases.

**[Download Deep Dive for Windows x64](https://github.com/101shreshth/Deep-Dive/releases/latest/download/Deep-Dive-Setup.exe)** · [Release notes](https://github.com/101shreshth/Deep-Dive/releases/latest) · [SHA-256](https://github.com/101shreshth/Deep-Dive/releases/latest/download/Deep-Dive-Setup.exe.sha256)

[Get started](#get-started) · [Saved tasks](#saved-tasks) · [Benchmark](#benchmark) · [Updates](#updates) · [Controls](#controls) · [Model and effort guide](docs/model-guide.md) · [Benchmarks](docs/benchmarks.md) · [Build and update](docs/maintenance.md)

*The tasks, times and provider in these pictures are made-up sample data. You choose your own provider.*

## Get started

1. Quit any running copy of BUADive, Hell Dive or Deep Dive from its tray menu. [Download Deep-Dive-Setup.exe](https://github.com/101shreshth/Deep-Dive/releases/latest/download/Deep-Dive-Setup.exe) and double-click it. It installs for your Windows account, creates a Start menu shortcut and opens Deep Dive. You do not need Git or Rust.
2. Open **Settings → Providers**, connect a provider such as Claude Code or Codex and sign in through that provider. Choose your model and effort under **Model**. Optional **Auto effort** uses Low for simple commands, Medium for routine work and High for complex requests. Switching effort can be slower on Claude Code. Your existing usage limits and charges apply.
3. For speech, choose your microphone and install a local model under **Settings → Voice**. **English only** uses Cohere Transcribe 2 Nano. **Roman Hinglish** uses Whisper Small and writes mixed Hindi and English in Roman letters. Check the transcript before relying on mixed commands. For other languages, choose **More models**. The first request may take longer while the GPU warms up.
4. Try **Open my Downloads folder**. Use **Esc** to stop an active task.

The installer is unsigned. Windows may display an unknown publisher warning. [Verify the download](docs/maintenance.md#install-the-windows-release) or [build from source](docs/maintenance.md#build-from-source).

## Saved tasks

![The saved tasks library with two demo commands](assets/app-saved-tasks.png)

Save a request once, then repeat it when you choose. A saved task contains a name and instructions. The assistant plans each run against the current desktop. It does not replay recorded mouse movements or run on a timer.

| What you want | Say or type |
| --- | --- |
| Save your latest request | “Remember this as Morning review” |
| Save a new instruction directly | “Remember task Editing setup to open Premiere Pro” |
| See the library | “Show my saved tasks” |
| Repeat a task | “Run saved task Morning review” |

Use **Saved tasks → New task** to write longer instructions, or choose **Save task** on a timeline entry. The list has **Run**, **Edit** and **Delete** controls. A second click confirms deletion. Use a short, distinctive name. Matching ignores case and extra spaces. An unknown name opens the list, and a duplicate name keeps the original. Finish any active task before starting another.

The library is loaded on demand from `%APPDATA%\BUADive-Personal\saved-tasks.json`. Ordinary commands do not search this file or add its contents to a model prompt. When you run a saved task, its instructions enter the usual assistant session with that session's context.

## Benchmark

![The Benchmark page comparing models, with each result split into getting ready, waiting for the model, actions and checking the screen](assets/app-benchmark.png)

The **Benchmark** page times the whole loop, from the end of your request until the task is done, and shows where the time goes. Pick any of your signed-in models and efforts and press **Start**. Each run does the same small task in a test window while a live timer counts, and the table ranks the models fastest first. Runs use your plan like normal tasks do and never change your selected model.

It also shows how long your own tasks take. Only the times, model and number of steps are saved on your PC, never what you asked.

## Updates

![The Updates page with the installed version and its patch notes](assets/app-updates.png)

From v6.3.0, open **Settings → Updates** and click **Update to** the new version. Deep Dive downloads it from this repository, checks it and restarts. Your settings, saved tasks and voice models stay. Nothing installs on its own.

## Controls

![Resting pill](assets/pill-resting.png) · ![Listening pill with separate microphone and stop buttons](assets/pill-listening.png)

| Action | Control |
| --- | --- |
| Speak or mute | Click the resting pill to listen. Click the mic to mute. **Alt + Shift + Space** also toggles listening |
| Type in the pill | Click the text area of the expanded compact pill. Press Enter to send or Esc to cancel |
| Change the pill’s position or visibility | In **Settings → Controls**, choose bottom placement, floating mode or speech-only visibility |
| Stop a task or dismiss a reply | **Esc** or the square Stop button for a running task |
| Reassign the mic shortcut | Click the shortcut keys beside **Voice** |
| Move the pill | Drag it |
| Pin the reply position | Hold **Shift** and drag the pill |
| Restore automatic placement | **Shift + right-click** the pill or use **Settings → Controls → Reset positions** |
| Toggle compact and detailed modes | Right-click the pill |
| Read a longer reply | Open **Timeline** |
| Keep responses inside the pill | Disable **Answers on screen** in **Settings → Controls** |

Say **Open Claude** or **Open ChatGPT** to use the installed Windows app. Ask for **Open Claude in Chrome** or supply a URL to use a browser.

## Privacy and safety

Speech recognition runs locally. Cloud providers can receive task instructions, screen content and other desktop context while working. Close sensitive windows first and review important actions. Settings, including any direct API keys, and saved tasks are local files. Keep passwords, private keys and confidential material out of saved instructions, screenshots and issue reports. See [privacy and troubleshooting](docs/maintenance.md#privacy-and-troubleshooting).

## Documentation and credits

- [Build, install, update, troubleshoot and contribute](docs/maintenance.md)
- [Release history](CHANGELOG.md) · [GitHub releases](https://github.com/101shreshth/Deep-Dive/releases)
- [Benchmark results and how to repeat the measurements](docs/benchmarks.md)
- [Original BUADive README](UPSTREAM.md) · [Original model guide](MODELS.md) · [Original architecture and roadmap](DIVE5.md)

Deep Dive is an independent Windows fork maintained by [101shreshth](https://github.com/101shreshth). Credit for the original agent, desktop automation, speech infrastructure, provider integrations, test suite and upstream documentation belongs to **Ali Sharjeel and the BUADive contributors**. The original [MIT licence and copyright notice](LICENSE) are preserved. Upstream downloads, demonstrations, support channels and platform-specific instructions refer to the original project.
