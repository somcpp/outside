//! Changes the wallpaper, and puts the user's own back afterwards.
use crate::paint::{bmp, Look};
use crate::sky::Kind;
use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc::{channel, Sender}};
use std::{fs, path::{Path, PathBuf}};
use windows::core::{Result, HSTRING, PCWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{Common::ITEMIDLIST, *};

/// Set when someone else has changed the wallpaper, so ours should stop.
pub static STEP_ASIDE: AtomicBool = AtomicBool::new(false);

pub enum Job { Paint(Look, usize, usize), /** Put the original back, then answer. */ Restore(Sender<()>) }

pub fn spawn(dir: PathBuf) -> Sender<Job> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let mut flip = false;
        while let Ok(mut job) = rx.recv() {
            while let (Job::Paint(..), Ok(next)) = (&job, rx.try_recv()) { job = next } // only the newest matters
            match job {
                Job::Paint(look, w, h) => { flip = !flip; let _ = show(&dir, &look, w, h, flip); }
                Job::Restore(done) => { let _ = restore(&dir); let _ = done.send(()); }
            }
        }
    });
    tx
}

fn desktop() -> Result<IDesktopWallpaper> { unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) } }

fn text(p: windows::core::PWSTR) -> String {
    unsafe { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s }
}

/// A picture the user has supplied for this sky, such as `snow-night.jpg` or `night.png`.
fn own_picture(dir: &Path, l: &Look) -> Option<PathBuf> {
    let time = if l.alt < -6.0 { "night" } else if l.alt < 6.0 { "dusk" } else { "day" };
    let kind = match l.kind { Kind::Clear => "clear", Kind::Cloudy => "cloudy", Kind::Fog => "fog", Kind::Rain => "rain", Kind::Storm => "storm", Kind::Snow => "snow" };
    [format!("{kind}-{time}"), kind.into(), time.into()].iter()
        .flat_map(|n| ["jpg", "jpeg", "png", "bmp"].map(|e| dir.join("wallpapers").join(format!("{n}.{e}"))))
        .find(|p| p.is_file())
}

/// The picture on the main screen; empty for a plain colour.
fn current(d: &IDesktopWallpaper) -> String {
    unsafe { d.GetMonitorDevicePathAt(0).and_then(|m| { let r = d.GetWallpaper(PCWSTR(m.0)); CoTaskMemFree(Some(m.0 as _)); r }).map(text).unwrap_or_default() }
}

fn show(dir: &Path, l: &Look, w: usize, h: usize, flip: bool) -> Result<()> {
    // A saved original means ours should be up. If it is not, the user or another
    // app has chosen something newer, and that choice stands.
    if dir.join("original.txt").exists() {
        let now = current(&desktop()?);
        if !now.is_empty() && !Path::new(&now).starts_with(dir) {
            let _ = fs::remove_file(dir.join("original.txt"));
            STEP_ASIDE.store(true, Relaxed);
            return Ok(());
        }
    }
    backup(dir)?;
    let path = own_picture(dir, l).unwrap_or_else(|| dir.join(if flip { "wallpaper-a.bmp" } else { "wallpaper-b.bmp" }));
    if !path.starts_with(dir.join("wallpapers")) { fs::write(&path, bmp(w, h, l)).map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string()))? }
    unsafe {
        let d = desktop()?;
        d.SetWallpaper(None, &HSTRING::from(path.as_os_str()))?;
        d.SetPosition(DWPOS_FILL)
    }
}

/// Remembers what the desktop showed before us: line 1 the type, 2 the position,
/// 3 and 4 the slideshow options and interval, then the pictures.
fn backup(dir: &Path) -> Result<()> {
    let file = dir.join("original.txt");
    if file.exists() { return Ok(()) } // ours is showing; the original is already saved
    unsafe {
        let d = desktop()?;
        let pos = d.GetPosition().map_or(DWPOS_FILL.0, |p| p.0);
        let (mut opt, mut tick) = (DESKTOP_SLIDESHOW_OPTIONS(0), 0);
        let mut pics = vec![];
        let mut kind = "picture";
        if d.GetStatus().is_ok_and(|s| s.0 & DSS_SLIDESHOW.0 != 0) {
            let _ = d.GetSlideshowOptions(&mut opt, &mut tick);
            if let Ok(items) = d.GetSlideshow() {
                for i in 0..items.GetCount().unwrap_or(0) { if let Ok(p) = items.GetItemAt(i).and_then(|x| x.GetDisplayName(SIGDN_FILESYSPATH)) { pics.push(text(p)) } }
            }
            if !pics.is_empty() { kind = "slideshow" }
        }
        if pics.is_empty() {
            // Windows keeps the picture on show here, even if its source file has gone.
            let shown = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Microsoft\\Windows\\Themes\\TranscodedWallpaper");
            let mut p = d.GetWallpaper(None).map(text).unwrap_or_default();
            if p.is_empty() || !Path::new(&p).is_file() || Path::new(&p) == shown {
                let copy = dir.join("original.jpg");
                p = if fs::copy(&shown, &copy).is_ok() { copy.display().to_string() } else { String::new() };
            }
            pics.push(p); // empty means a plain colour
        }
        let s = format!("{kind}\n{pos}\n{}\n{tick}\n{}\n", opt.0, pics.join("\n"));
        fs::write(file, s).map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string()))
    }
}

fn restore(dir: &Path) -> Result<()> {
    let file = dir.join("original.txt");
    let Ok(s) = fs::read_to_string(&file) else { return Ok(()) };
    let l: Vec<&str> = s.lines().collect();
    let num = |i: usize| l.get(i).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
    unsafe {
        let d = desktop()?;
        // If the user has picked a new wallpaper since, theirs wins.
        let now = current(&d);
        if now.is_empty() || Path::new(&now).starts_with(dir) {
            if l.first() == Some(&"slideshow") {
                let ids: Vec<*const ITEMIDLIST> = l[4..].iter().map(|p| ILCreateFromPathW(&HSTRING::from(*p)) as *const ITEMIDLIST).filter(|p| !p.is_null()).collect();
                let items = SHCreateShellItemArrayFromIDLists(&ids);
                for i in ids { ILFree(Some(i)) }
                d.SetSlideshow(&items?)?;
                let _ = d.SetSlideshowOptions(DESKTOP_SLIDESHOW_OPTIONS(num(2)), num(3) as u32);
            } else {
                d.SetWallpaper(None, &HSTRING::from(l.get(4).copied().unwrap_or("")))?;
            }
            d.SetPosition(DESKTOP_WALLPAPER_POSITION(num(1)))?;
        }
    }
    let _ = fs::remove_file(file);
    Ok(())
}

