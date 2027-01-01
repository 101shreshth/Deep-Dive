# Deep Dive on Windows

[Overview and voice commands](../README.md) · [Benchmarks](benchmarks.md) · [Upstream project](https://github.com/AliSharjeell/BUADive)

## Install the Windows release

Download [Deep-Dive-Setup.exe](https://github.com/101shreshth/Deep-Dive/releases/latest/download/Deep-Dive-Setup.exe) and keep its filename. Quit Deep Dive from the tray before updating. Double-click the file to install and launch it for your account. You can reopen it from Start. You will need your own AI provider account. Voice models are installed separately in Settings.

The installer is unsigned. To check it against the [published SHA-256 file](https://github.com/101shreshth/Deep-Dive/releases/latest/download/Deep-Dive-Setup.exe.sha256), download both files from the same release and run this in their folder in PowerShell.

```powershell
$expected = (Get-Content -LiteralPath .\Deep-Dive-Setup.exe.sha256 -Raw).Split(' ')[0]
$actual = (Get-FileHash -LiteralPath .\Deep-Dive-Setup.exe -Algorithm SHA256).Hash
if ($expected -notmatch '^[0-9a-f]{64}$' -or $actual -ne $expected) { throw 'Checksum mismatch. Do not run the file.' }
"Checksum matches"
```

This checks file integrity. It does not establish a verified Windows publisher. To install without opening Deep Dive, use `.\Deep-Dive-Setup.exe --no-launch`.

## Moving from Hell Dive

Quit Hell Dive and disable its launch at sign-in before migrating. Deep Dive uses the existing `%APPDATA%\BUADive-Personal` profile and local speech model files. The program has a new installation folder and shortcut. Use only one app at a time because they share shortcuts and settings.

## Versioned releases

Each published update needs a higher workspace version in `Cargo.toml`, refreshed workspace entries in `Cargo.lock` and a [changelog entry](../CHANGELOG.md). Use a patch increment for fixes, a minor increment for features and a major increment for incompatible changes. Run the Windows checks, then publish the verified installer and its checksum under a new `vMAJOR.MINOR.PATCH` tag matching the executable. Keep previous releases intact. The manual Windows workflow checks the version against published releases before packaging. Publish from `main` only.

## Build from source

Use a Windows x64 desktop session. Install [Git](https://git-scm.com/downloads/win) and [Rust through rustup](https://rustup.rs/). For the default MSVC toolchain, install Visual Studio Build Tools with Desktop development with C++ and a Windows SDK. A matching MinGW-w64 linker also works with the GNU toolchain. The project pins Rust in [rust-toolchain.toml](../rust-toolchain.toml) and dependencies in [Cargo.lock](../Cargo.lock). The first build needs internet access and can take several minutes.

Run in PowerShell from a folder where you keep projects.

```powershell
git clone https://github.com/101shreshth/Deep-Dive.git
Set-Location Deep-Dive
cargo build --locked --release -p buadive-app
if ($LASTEXITCODE) { throw "Build failed" }
.\target\release\buadive.exe gui
```

If you set `CARGO_TARGET_DIR`, substitute that directory for `target` throughout. To add your own spoken names, use **Settings → Voice → Your own names for Deep Dive**. They apply before saved-task commands, stay in `config.json` and do not activate the microphone.

To install for your Windows account, quit all copies from the notification area first. Run these commands in the same checkout. Only use the executable you just built.

```powershell
Copy-Item -LiteralPath .\target\release\buadive.exe -Destination .\target\release\Deep-Dive-Setup.exe
& .\target\release\Deep-Dive-Setup.exe
```

This installs `%LOCALAPPDATA%\Programs\Deep Dive\Deep Dive.exe`, adds a Start menu shortcut and launches Deep Dive. The original app uses a separate directory. Avoid running both copies at once. macOS and Linux remain upstream reference platforms for this fork.

## Privacy and troubleshooting

- **Providers** — Choose a provider and sign in through its own app or CLI. Review provider permissions and quota. Local transcription still sends the resulting task to your selected provider when it needs the agent. Keep the desktop free of sensitive material during automation.
- **Local data** — The Windows profile is `%APPDATA%\BUADive-Personal`. It contains settings in `config.json` and, after your first save, instructions in `saved-tasks.json`. These are readable files. Avoid storing credentials in tasks. Some voice assets are shared with BUADive. Back up the profile privately before upgrading. Exit the app before restoring files.
- **Saved tasks** — Use a specific instruction that makes sense outside the conversation. “Remember this” stores the latest request and derives a name from the first few words. “Remember this as Morning review” sets a name. To reuse an older request, open that timeline entry and click **Save task**. This captures the request, excluding screenshots and the action log. If a name was misheard, open **Saved tasks** and edit it. If loading fails, the app keeps the unreadable file intact. Restore a known-good backup.
- **Voice** — Enable Windows microphone access, choose the correct device, and install a local speech model. If GPU initialisation fails, disable acceleration and retry on CPU. English and Vietnamese are explicit Cohere language options. Use Auto for multilingual recognition.
- **Pill or replies off screen** — Use **Settings → Controls → Reset positions**. If a shortcut fails, quit duplicate apps and check the configured hotkey. If a desktop assistant is missing, install its Windows app or ask for the browser explicitly.
- **Trouble reports** — Open an issue on [this fork](https://github.com/101shreshth/Deep-Dive/issues). Include the commit, Windows version, model and minimal steps with invented data. Remove API keys, local filenames, account information, screen contents and conversation history.

## Updating and removing Deep Dive

From v6.3.0, open **Settings → Updates** and click **Update to** the new version. Deep Dive downloads the installer from this repository's latest release, checks its size and SHA-256 against GitHub, replaces itself and restarts. It never installs on its own, and it waits for a running task. From an older version, or if that fails, close Deep Dive and run the [latest installer](https://github.com/101shreshth/Deep-Dive/releases/latest/download/Deep-Dive-Setup.exe). Both keep your profile. Back up the installed executable and profile first if you may want to roll back. For source builds, from a clean checkout, run `git switch main` and `git pull --ff-only origin main`, repeat the build and checks below, quit Deep Dive, then repeat setup. To roll back, quit the app and restore the previous executable. Windows automatic installation of the original BUADive release is disabled.

To remove this build, disable launch at sign-in in Controls, quit from the tray and remove the Deep Dive installation directory and the Deep Dive Start menu shortcut. Keep the profile if you want your saved tasks later. Removing the profile erases local settings and tasks. Leave shared voice assets in place if you still use BUADive.

## Reviewing BUADive updates

The history includes the original BUADive v5.0.0 base. The `upstream-snapshot` branch preserves the upstream tip at fork creation. The `upstream` remote points to the original project. The optional script requires Git with `merge-tree --write-tree` support, PowerShell and a signed-in GitHub CLI. On a fresh clone, add the remote once.

```powershell
git remote add upstream https://github.com/AliSharjeell/BUADive.git
.\scripts\check-personal-upstream.ps1
```

The script fetches the latest stable tag into a separate tracking reference. It compares that release to local `main`, reports overlapping files and previews the merge without changing the checkout. It never installs software or schedules itself.

| Result | Next step |
| --- | --- |
| Current | The latest stable tag is already an ancestor of main. |
| Review | Inspect the diff for changed behaviour, permissions and dependencies. |
| Overlap | Review files changed on both sides even when Git can combine the lines. |
| Conflicts | Reconcile each conflict in an isolated branch before testing. |

Review each release before merging or installing. Preserve the separate profile, saved commands, native opening of desktop apps, visual identity, voice controls, GPU support, movable overlays and disabled upstream installer. Inspect changes to build scripts and dependencies before running them. Never publish a build with personal aliases or example data taken from a real user.

## Testing and contributions

Start from an up-to-date branch, keep patches focused and include a regression test. Run the commands below in a clean checkout. Native smoke tests open a temporary Windows test window. Screenshots use demo data.

```powershell
cargo test --locked -p buadive-app -p buadive-core -p buadive-voice --lib --bins -- saved_task app_command:: steerer:: companion:: notch:: app_control::
cargo test --locked -p buadive-cursor --lib -- caption:: placement:: typography::
cargo build --locked --release -p buadive-app
.\target\release\buadive.exe test-suite --mode native
.\target\release\buadive.exe snap --tab tasks --out target\tasks.png
.\target\release\buadive.exe snap --tab notch --out target\pill.png
```

Check both a narrow and a wide window, draft preservation, voice command routing, cancellation and app launch behaviour. Test with a temporary profile before changing data formats. Review the staged diff for credentials, private paths and generated files. The original [MIT licence](../LICENSE) applies.
