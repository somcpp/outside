//! One-click install. The same exe is the installer when its name contains
//! "setup": it copies itself into the user's own programs folder, so no
//! administrator rights are needed, and starts from there.
use crate::{CLASS, RUN, RUN_NAME};
use std::os::windows::process::CommandExt;
use std::{env, fs, path::PathBuf, process::Command};
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::{Com::*, Registry::*, Threading::*};
use windows::Win32::UI::{Shell::*, WindowsAndMessaging::*};

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Outside");

fn folder(var: &str) -> PathBuf { PathBuf::from(env::var_os(var).unwrap_or_default()) }
fn home() -> PathBuf { folder("LOCALAPPDATA").join("Programs").join("Outside") }
fn shortcut() -> PathBuf { folder("APPDATA").join("Microsoft\\Windows\\Start Menu\\Programs\\Outside.lnk") }
fn fail(e: std::io::Error) -> windows::core::Error { windows::core::Error::new(E_FAIL, e.to_string()) }

/// Handles installing and uninstalling. False means: just run the app.
pub fn handled() -> Result<bool> {
    let me = env::current_exe().map_err(fail)?;
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--uninstall") {
        let sure = args.iter().any(|a| a == "--quiet") || unsafe {
            MessageBoxW(None, w!("Remove Outside from this PC?\n\nYour own wallpaper comes back, and pictures you added to its wallpapers folder are kept."), w!("Outside"), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND) == IDYES
        };
        if sure { uninstall()? }
        return Ok(true);
    }
    if me.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup")) {
        install(&me)?;
        return Ok(true);
    }
    Ok(false)
}

/// Asks a running copy to quit, which also puts the wallpaper back, and waits for it.
fn close_running() {
    unsafe {
        let Ok(h) = FindWindowW(CLASS, None) else { return };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let p = OpenProcess(PROCESS_SYNCHRONIZE, false, pid);
        let _ = PostMessageW(h, WM_CLOSE, None, None);
        if let Ok(p) = p { WaitForSingleObject(p, 12_000); let _ = CloseHandle(p); }
    }
}

fn set(name: PCWSTR, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<()> {
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, name, kind.0, Some(data.as_ptr() as _), data.len() as u32).ok() }
}
fn text(name: PCWSTR, v: &str) -> Result<()> {
    set(name, REG_SZ, &v.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>())
}

fn install(me: &PathBuf) -> Result<()> {
    close_running();
    let exe = home().join("Outside.exe");
    fs::create_dir_all(home()).map_err(fail)?;
    fs::copy(me, &exe).map_err(fail)?;
    let path = exe.display().to_string();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(path.as_str()))?;
        link.SetDescription(w!("Brings the weather outside onto your desktop"))?;
        let _ = fs::create_dir_all(shortcut().parent().unwrap());
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(shortcut().as_os_str()), true)?;
        // Someone who already starts it with Windows should now start this copy.
        if RegGetValueW(HKEY_CURRENT_USER, RUN, RUN_NAME, RRF_RT_REG_SZ, None, None, None).is_ok() {
            let v: Vec<u16> = format!("\"{path}\"\0").encode_utf16().collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, RUN_NAME, REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2);
        }
    }
    text(w!("DisplayName"), "Outside")?;
    text(w!("DisplayVersion"), env!("CARGO_PKG_VERSION"))?;
    text(w!("DisplayIcon"), &path)?;
    text(w!("InstallLocation"), &home().display().to_string())?;
    text(w!("UninstallString"), &format!("\"{path}\" --uninstall"))?;
    text(w!("QuietUninstallString"), &format!("\"{path}\" --uninstall --quiet"))?;
    let kb = fs::metadata(&exe).map_or(0, |m| m.len() / 1024) as u32;
    for (n, v) in [(w!("NoModify"), 1), (w!("NoRepair"), 1), (w!("EstimatedSize"), kb)] { set(n, REG_DWORD, &u32::to_le_bytes(v))? }
    Command::new(&exe).current_dir(home()).spawn().map_err(fail)?;
    Ok(())
}

fn uninstall() -> Result<()> {
    close_running();
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, RUN_NAME);
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
    }
    let _ = fs::remove_file(shortcut());
    let data = folder("APPDATA").join("Outside");
    for f in ["settings.txt", "wallpaper-a.bmp", "wallpaper-b.bmp"] { let _ = fs::remove_file(data.join(f)); }
    // These go only if they are empty, so pictures the user added survive.
    let _ = fs::remove_dir(data.join("wallpapers"));
    let _ = fs::remove_dir(&data);
    // A running exe cannot delete itself, so a hidden command does it a moment later.
    let (exe, dir) = (home().join("Outside.exe"), home());
    if env::current_exe().is_ok_and(|e| e == exe) {
        const NO_WINDOW: u32 = 0x0800_0000;
        let _ = Command::new("cmd").raw_arg(format!("/d /c ping -n 3 127.0.0.1 >nul & del \"{}\" & rmdir \"{}\"", exe.display(), dir.display()))
            .current_dir(env::temp_dir()).creation_flags(NO_WINDOW).spawn();
    }
    Ok(())
}
