//! Per-user Windows setup. The release asset is the application itself.
use anyhow::{Context, Result};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows::{
    Win32::{
        System::Com::*,
        UI::Shell::{
            IShellLinkW, PropertiesSystem::{IPropertyStore, PROPERTYKEY},
            SetCurrentProcessExplicitAppUserModelID, ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface, PCWSTR, w},
};
pub const ASSET: &str = "Deep-Dive-Setup.exe";

/// The taskbar files the app under this name. Under the executable's path, it keeps the first icon it saw there.
const APP_ID: PCWSTR = w!("101shreshth.DeepDive");
const PKEY_APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
const LOGO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/buadive.ico"));

/// Call before the first window opens.
pub fn identify() {
    if let Err(e) = unsafe { SetCurrentProcessExplicitAppUserModelID(APP_ID) } {
        tracing::warn!("The taskbar identity could not be set: {e}");
    }
}

/// Named after its contents, so a new logo is a new file and Windows cannot show its saved copy of the old one.
fn logo_file(folder: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    folder.join(format!("logo-{}.ico", &format!("{:x}", Sha256::digest(LOGO))[..8]))
}

fn shortcut_path() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("APPDATA").context("Missing AppData")?)
        .join(r"Microsoft\Windows\Start Menu\Programs\Deep Dive.lnk"))
}

/// An update replaces only the executable. Its first start brings the Start menu up to date.
pub fn refresh_shortcut(target: &Path) -> Result<()> {
    let shortcut = shortcut_path()?;
    let folder = target.parent().context("Missing installation folder")?;
    if shortcut.is_file() && !logo_file(folder).is_file() {
        save_shortcut(target, &shortcut)?;
    }
    Ok(())
}

fn save_shortcut(target: &Path, shortcut: &Path) -> Result<()> {
    let folder = target.parent().context("Missing installation folder")?;
    let logo = logo_file(folder);
    fs::write(&logo, LOGO).context("Could not install the Deep Dive icon")?;
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().context("Could not initialize Windows shortcuts")?;
        let result = (|| -> Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(target))?;
            link.SetWorkingDirectory(&HSTRING::from(folder))?;
            link.SetIconLocation(&HSTRING::from(logo.as_path()), 0)?;
            let store: IPropertyStore = link.cast()?;
            store.SetValue(&PKEY_APP_ID, &APP_ID.to_string()?.as_str().into())?;
            store.Commit()?;
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(shortcut), true)?;
            Ok(())
        })();
        CoUninitialize();
        result.context("Could not save the Start menu shortcut")
    }
}

pub fn installed_path() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing LocalAppData")?)
            .join("Programs")
            .join("Deep Dive")
            .join("Deep Dive.exe"),
    )
}

pub fn updates_dir() -> Result<PathBuf> {
    Ok(installed_path()?.parent().context("Missing installation folder")?.join("Updates"))
}

/// Retries brief Windows Defender / sharing locks when moving freshly written executables.
pub fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..15 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let retryable = err.kind() == std::io::ErrorKind::PermissionDenied
                    || matches!(err.raw_os_error(), Some(5 | 32));
                if !retryable || attempt == 14 {
                    return Err(err);
                }
                last_err = Some(err);
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

fn copy_app(source: &Path, target: &Path, shortcut: &Path) -> Result<()> {
    let folder = target.parent().context("Missing installation folder")?;
    fs::create_dir_all(folder).context("Could not create the installation directory")?;
    fs::create_dir_all(shortcut.parent().context("Missing Start menu")?).context("Could not create the Start menu directory")?;
    fs::write(folder.join("LICENSE.txt"), include_bytes!("../../../../LICENSE"))
        .context("Could not install the Deep Dive licence")?;
    fs::write(folder.join("Inter-LICENSE.txt"), include_bytes!("../../../../assets/fonts/Inter-LICENSE.txt"))
        .context("Could not install the font licence")?;
    let temp = target.with_extension(format!("{}.tmp", std::process::id()));
    fs::copy(source, &temp).context("Could not copy the application into the installation directory")?;
    if let Err(err) = rename_with_retry(&temp, target) {
        let _ = fs::remove_file(&temp);
        return Err(err).context("Close Deep Dive and try setup again");
    }
    save_shortcut(target, shortcut)
}

/// Explorer may give setup a private console that has already been detached.
/// Do not duplicate invalid console handles into the installed GUI process.
pub fn launch_app(target: &Path) -> Result<()> {
    Command::new(target)
        .current_dir(target.parent().context("Missing application directory")?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .spawn()
        .with_context(|| format!("Could not launch {}", target.display()))?;
    Ok(())
}

pub fn setup(source: &Path, launch: bool) -> Result<()> {
    let target = installed_path()?;
    copy_app(source, &target, &shortcut_path()?)?;
    if launch {
        launch_app(&target)?;
    }
    Ok(())
}

pub fn is_setup(path: &Path) -> bool {
    path.file_name().and_then(|f| f.to_str()).is_some_and(|s| {
        // A second download in a browser commonly gets a numbered suffix.
        let lower = s.to_ascii_lowercase();
        ["deep-dive-setup", "bua-dive-setup"].iter().any(|stem| {
            let Some(suffix) = lower.strip_prefix(stem).and_then(|v| v.strip_suffix(".exe")) else {
                return false;
            };
            suffix.is_empty() || suffix.strip_prefix(" (").and_then(|v| v.strip_suffix(')'))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
    })
}

pub fn report_error(error: &anyhow::Error) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(format!("{error:#}")),
            windows::core::w!("Deep Dive setup"),
            MB_ICONERROR,
        );
    }
}

#[test]
fn recognises_setup_downloads_only() {
    for name in [ASSET, "Deep-Dive-Setup (1).exe", "deep-dive-setup (42).EXE", "BUA-Dive-Setup.exe"] {
        assert!(is_setup(Path::new(name)), "{name}");
    }
    for name in ["Deep Dive.exe", "buadive.exe", "Deep-Dive-Setup ().exe", "Deep-Dive-Setup (2).exe.bak"] {
        assert!(!is_setup(Path::new(name)), "{name}");
    }
}

#[cfg(test)]
fn shortcut_details(shortcut: &Path) -> Result<(String, PathBuf)> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?.Load(&HSTRING::from(shortcut), STGM_READ)?;
            let (mut path, mut index) = ([0u16; 1024], 0);
            link.GetIconLocation(&mut path, &mut index)?;
            let path = String::from_utf16_lossy(&path);
            let id = link.cast::<IPropertyStore>()?.GetValue(&PKEY_APP_ID)?;
            Ok((id.to_string(), PathBuf::from(path.trim_end_matches('\0'))))
        })();
        CoUninitialize();
        result
    }
}

#[test]
fn install_and_replace_in_isolated_profile() -> Result<()> {
    let folder = std::env::temp_dir().join(format!("bua-package-{}", std::process::id()));
    fs::create_dir(&folder)?;
    let source = folder.join(ASSET);
    let target = folder.join("app").join("Deep Dive.exe");
    let link = folder.join("Start Menu").join("Deep Dive.lnk");
    for data in [b"old", b"new"] {
        fs::write(&source, data)?;
        copy_app(&source, &target, &link)?;
        assert_eq!(fs::read(&target)?, data);
        assert_eq!(shortcut_details(&link)?, ("101shreshth.DeepDive".into(), logo_file(&folder.join("app"))));
        assert!(folder.join("app/LICENSE.txt").is_file());
        assert!(folder.join("app/Inter-LICENSE.txt").is_file());
    }
    fs::remove_dir_all(folder)?;
    Ok(())
}
