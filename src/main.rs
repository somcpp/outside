#![windows_subsystem = "windows"]
//! Outside: brings the weather, season and sky outside onto the desktop.
mod gpu;
mod paint;
mod setup;
mod sim;
mod sky;
mod wall;

use gpu::{Gpu, Quad, MAX};
use sim::{Ledge, Sim, World, CELL};
use sky::{Kind, Place, Season, Weather};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use std::{env, fs, path::PathBuf};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::*;
use windows::Win32::System::{LibraryLoader::GetModuleHandleW, Power::*, SystemInformation::*, Threading::CreateMutexW, Time::*};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("OutsideOverlay");
const CITY: PCWSTR = w!("OutsideCity");
const WM_TRAY: u32 = WM_APP + 1;
const WM_CITY: u32 = WM_APP + 2; // lparam: Box<String>, what was typed
const WM_PLACE: u32 = WM_APP + 3; // lparam: Box<Result<Option<Place>>>
const LEVELS: [(&str, f32); 4] = [("Whisper", 0.45), ("Soft", 1.0), ("Full", 1.8), ("Blizzard", 3.6)];
const SCENES: [(&str, Option<Kind>); 7] = [("Real weather", None), ("Snow", Some(Kind::Snow)), ("Rain", Some(Kind::Rain)), ("Storm", Some(Kind::Storm)), ("Fog", Some(Kind::Fog)), ("Cloudy", Some(Kind::Cloudy)), ("Clear", Some(Kind::Clear))];

// The window procedure only queues events, because Windows may call it in the
// middle of our own API calls.
thread_local!(static EVENTS: RefCell<Vec<(u32, WPARAM, LPARAM)>> = const { RefCell::new(vec![]) });
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY | WM_CITY | WM_PLACE | WM_HOTKEY | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_CLOSE => {
            EVENTS.with_borrow_mut(|e| e.push((msg, wp, lp)));
            return LRESULT(0);
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ if msg != 0 && msg == TASKBAR_CREATED.load(Relaxed) => EVENTS.with_borrow_mut(|e| e.push((msg, wp, lp))),
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

extern "system" fn city_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_COMMAND && matches!(wp.0 & 0xFFFF, 1 | 2) {
            if wp.0 & 0xFFFF == 1 {
                let mut buf = [0u16; 128];
                let n = GetDlgItemTextW(hwnd, 10, &mut buf) as usize;
                let text = String::from_utf16_lossy(&buf[..n]).trim().to_string();
                if let Ok(main) = FindWindowW(CLASS, None) { let _ = PostMessageW(main, WM_CITY, None, LPARAM(Box::into_raw(Box::new(text)) as isize)); }
            }
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

struct Settings { level: usize, scene: usize, winter_snow: bool, warm: bool, wallpaper: bool, hide_capture: bool, snowballs: bool, place: Option<Place> }

impl Settings {
    fn load(dir: &PathBuf) -> Self {
        let t = fs::read_to_string(dir.join("settings.txt")).unwrap_or_default();
        let get = |k: &str| t.lines().find_map(|l| l.split_once('=').filter(|p| p.0 == k).map(|p| p.1.to_string()));
        let flag = |k: &str, d: bool| get(k).map_or(d, |v| v == "1");
        let num = |k: &str, d: usize, n: usize| get(k).and_then(|v| v.parse().ok()).filter(|v| *v < n).unwrap_or(d);
        let place = (|| Some(Place { name: get("city")?, lat: get("lat")?.parse().ok()?, lon: get("lon")?.parse().ok()? }))();
        Settings { level: num("level", 1, LEVELS.len()), scene: num("scene", 0, SCENES.len()), winter_snow: flag("winter_snow", true), warm: flag("warm_night", false), wallpaper: flag("wallpaper", true), hide_capture: flag("hide_from_capture", false), snowballs: flag("snowballs", true), place }
    }
    fn save(&self, dir: &PathBuf) {
        let b = |v: bool| v as u8;
        let mut s = format!("level={}\nscene={}\nwinter_snow={}\nwarm_night={}\nwallpaper={}\nhide_from_capture={}\nsnowballs={}\n", self.level, self.scene, b(self.winter_snow), b(self.warm), b(self.wallpaper), b(self.hide_capture), b(self.snowballs));
        if let Some(p) = &self.place { s += &format!("city={}\nlat={}\nlon={}\n", p.name.replace('\n', " "), p.lat, p.lon) }
        let _ = fs::write(dir.join("settings.txt"), s);
    }
}

/// Without a city, the time zone still gives a fair guess at sunrise and sunset.
fn guess_place() -> (f64, f64) {
    let mut z = TIME_ZONE_INFORMATION::default();
    unsafe { GetTimeZoneInformation(&mut z) };
    (27.0, -(z.Bias as f64) / 4.0)
}

/// What falls on screen, and what the sky in the wallpaper shows.
struct Outside { falling: Weather, sky: Kind, season: Season, sun: f32, rising: bool, snow_ground: bool }

fn resolve(s: &Settings, real: Option<Weather>) -> Outside {
    let (lat, lon) = s.place.as_ref().map_or_else(guess_place, |p| (p.lat, p.lon));
    let now = sky::unix_now();
    let (sun, rising) = sky::sun(now, lat, lon);
    let season = sky::season(unsafe { GetLocalTime() }.wMonth, lat);
    let calm = Weather { kind: Kind::Clear, power: 0.0, wind: 1.5, temp: if season == Season::Winter { 4.0 } else { 18.0 } };
    let mut f = real.unwrap_or(calm);
    if let Some(k) = SCENES[s.scene].1 { (f.kind, f.power) = (k, 0.6) }
    let sky = f.kind;
    // Dry winter days still get a light, imagined snowfall if the user wants it.
    let dream = s.scene == 0 && s.winter_snow && season == Season::Winter;
    if dream && matches!(f.kind, Kind::Clear | Kind::Cloudy) { (f.kind, f.power) = (Kind::Snow, 0.3) }
    Outside { falling: f, sky, season, sun, rising, snow_ground: sky == Kind::Snow || dream }
}

fn frame_of(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, 16).is_err() { let _ = GetWindowRect(h, &mut r); }
    }
    r
}
fn class_of(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) } as usize;
    String::from_utf16_lossy(&b[..n])
}

/// Top edges snow can rest on, front to back, with covered parts marked.
fn ledges(screen: RECT, s: f32) -> Vec<Ledge> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL { (*(l.0 as *mut Vec<HWND>)).push(h); TRUE }
    let mut all: Vec<HWND> = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
    let (mut out, mut above): (Vec<Ledge>, Vec<RECT>) = (vec![], vec![]);
    for h in all {
        unsafe {
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() { continue }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if cloaked != 0 || ex & WS_EX_TRANSPARENT.0 != 0 { continue }
            let class = class_of(h);
            let bar = class == "Shell_TrayWnd";
            if !bar && (ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || matches!(class.as_str(), "Progman" | "WorkerW")) { continue }
            let r = frame_of(h);
            if r.right - r.left < 160 || r.bottom - r.top < 30 { continue }
            // Maximised windows have no visible top edge to land on.
            if r.top > screen.top + 12 && r.top < screen.bottom - 8 && r.left < screen.right && r.right > screen.left {
                // Inset past the rounded corners.
                let (x0, x1) = (r.left.max(screen.left) + if bar { 0 } else { 6 }, r.right.min(screen.right) - if bar { 0 } else { 6 });
                let n = ((x1 - x0).max(0) as f32 / s / CELL) as usize;
                let open = (0..n).map(|k| {
                    let (x, y) = (x0 + ((k as f32 + 0.5) * CELL * s) as i32, r.top - 1);
                    !above.iter().any(|a| x >= a.left && x < a.right && y >= a.top && y < a.bottom)
                }).collect();
                out.push(Ledge { id: h.0 as isize, x: (x0 - screen.left) as f32 / s, y: (r.top - screen.top) as f32 / s, w: (x1 - x0) as f32 / s, open, bar });
            }
            above.push(r);
        }
    }
    out
}

/// True for games, videos and slides that fill the whole screen.
fn full_screen(screen: RECT) -> bool {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || matches!(class_of(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame") { return false }
        if GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 { return false }
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        r.left <= screen.left && r.top <= screen.top && r.right >= screen.right && r.bottom >= screen.bottom
    }
}

fn idle_secs() -> f32 {
    let mut l = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { let _ = GetLastInputInfo(&mut l); GetTickCount().wrapping_sub(l.dwTime) as f32 / 1000.0 }
}

struct App {
    hwnd: HWND, gpu: Gpu, sim: Sim, set: Settings, dir: PathBuf,
    weather: sky::Shared, ask: Sender<Option<Place>>, wall: Sender<wall::Job>,
    screen: RECT, scale: f32, hz: f32,
    paused: bool, pause_until: Option<Instant>, tip: String, painted: Option<(paint::Look, i32)>,
}

fn measure() -> (RECT, f32, f32) {
    unsafe {
        let m = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        let mut d = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        let _ = EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut d);
        (i.rcMonitor, x as f32 / 96.0, (d.dmDisplayFrequency as f32).max(30.0))
    }
}
fn size(r: RECT) -> (i32, i32) { (r.right - r.left, r.bottom - r.top) }

impl App {
    fn resize(&mut self) -> Result<()> {
        let (screen, scale, hz) = measure();
        self.hz = hz;
        if (screen, scale) != (self.screen, self.scale) {
            (self.screen, self.scale) = (screen, scale);
            let (w, h) = size(screen);
            unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, screen.left, screen.top, w, h, SWP_NOACTIVATE)? };
            self.renew()?;
            self.sim = Sim::new(w as f32 / scale, h as f32 / scale);
            self.painted = None;
        }
        Ok(())
    }
    fn renew(&mut self) -> Result<()> {
        let (w, h) = size(self.screen);
        // The old one must let go of the window before a new one can take it.
        self.gpu = Gpu::new(None, 8, 8)?;
        self.gpu = Gpu::new(Some(self.hwnd), w as u32, h as u32)?;
        Ok(())
    }

    fn paint_wall(&mut self, o: &Outside) {
        if !self.set.wallpaper { return }
        // Repaint often around sunrise and sunset, rarely otherwise.
        let a = o.sun.clamp(-18.0, 60.0);
        let step = if a.abs() < 10.0 { 2.0 } else { 12.0 };
        let look = paint::Look { alt: a, rising: o.rising, moon: sky::moon(sky::unix_now()), kind: o.sky, season: o.season, snow: o.snow_ground };
        let key = ((a / step).round() * step) as i32;
        let same = self.painted.is_some_and(|(p, k)| k == key && (p.rising, p.kind, p.season, p.snow) == (look.rising, look.kind, look.season, look.snow));
        if !same {
            self.painted = Some((look, key));
            let (w, h) = size(self.screen);
            let _ = self.wall.send(wall::Job::Paint(look, w as usize, h as usize));
        }
    }
    fn restore_wall(&mut self) {
        self.painted = None;
        let (tx, rx) = channel();
        let _ = self.wall.send(wall::Job::Restore(tx));
        let _ = rx.recv_timeout(Duration::from_secs(8));
    }

    fn update_tip(&mut self, o: &Outside, real: Option<Weather>) -> Result<()> {
        let kind = format!("{:?}", o.falling.kind).to_lowercase();
        let t = match (&self.set.place, real) {
            _ if self.paused => "Outside: paused".into(),
            (Some(p), Some(w)) => format!("Outside: {} {:.0}°C in {}", format!("{:?}", w.kind).to_lowercase(), w.temp, p.name),
            (Some(p), None) => format!("Outside: waiting for the weather in {}", p.name),
            _ => format!("Outside: {kind}. Right-click to set your city"),
        };
        if t != self.tip { self.tip = t; tray(self.hwnd, NIM_MODIFY, &self.tip)? }
        Ok(())
    }

    fn event(&mut self, (msg, wp, lp): (u32, WPARAM, LPARAM)) -> Result<()> {
        let _ = wp;
        match msg {
            WM_TRAY if matches!(lp.0 as u32, WM_RBUTTONUP | WM_LBUTTONUP) => self.menu()?,
            WM_HOTKEY => { self.paused = !self.paused; self.pause_until = None }
            WM_DISPLAYCHANGE | WM_DPICHANGED => self.resize()?,
            WM_CLOSE => self.quit()?,
            WM_CITY => {
                let text = unsafe { *Box::from_raw(lp.0 as *mut String) };
                if text.is_empty() {
                    self.set.place = None;
                    self.set.save(&self.dir);
                    let _ = self.ask.send(None);
                } else {
                    let to = self.hwnd.0 as isize;
                    std::thread::spawn(move || {
                        let _ = unsafe { CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
                        let r = Box::into_raw(Box::new(sky::find_place(&text))) as isize;
                        let _ = unsafe { PostMessageW(HWND(to as _), WM_PLACE, None, LPARAM(r)) };
                    });
                }
            }
            WM_PLACE => match unsafe { *Box::from_raw(lp.0 as *mut Result<Option<Place>>) } {
                Ok(Some(p)) => {
                    let _ = self.ask.send(Some(p.clone()));
                    self.set.place = Some(p);
                    self.set.save(&self.dir);
                }
                Ok(None) => say("No place with that name was found. Check the spelling, or try a bigger town nearby."),
                Err(_) => say("The weather service could not be reached. Check your internet connection and try again."),
            },
            _ if msg == TASKBAR_CREATED.load(Relaxed) => tray(self.hwnd, NIM_ADD, &self.tip)?,
            _ => {}
        }
        Ok(())
    }

    fn quit(&mut self) -> Result<()> {
        self.restore_wall();
        tray(self.hwnd, NIM_DELETE, "")?;
        unsafe { DestroyWindow(self.hwnd) }
    }

    fn menu(&mut self) -> Result<()> {
        unsafe {
            let tick = |on: bool| MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED };
            let (m, lv, sc) = (CreatePopupMenu()?, CreatePopupMenu()?, CreatePopupMenu()?);
            for (i, l) in LEVELS.iter().enumerate() { AppendMenuW(lv, tick(i == self.set.level), 100 + i, &HSTRING::from(l.0))? }
            for (i, l) in SCENES.iter().enumerate() { AppendMenuW(sc, tick(i == self.set.scene), 200 + i, &HSTRING::from(l.0))? }
            AppendMenuW(m, tick(self.paused), 1, w!("Pause\tCtrl+Alt+O"))?;
            AppendMenuW(m, MF_STRING, 2, w!("Pause for an hour"))?;
            AppendMenuW(m, MF_SEPARATOR, 0, None)?;
            AppendMenuW(m, MF_POPUP, lv.0 as usize, w!("Intensity"))?;
            AppendMenuW(m, MF_POPUP, sc.0 as usize, w!("Weather"))?;
            let city = self.set.place.as_ref().map_or("Set your city…".into(), |p| format!("City: {}…", p.name));
            AppendMenuW(m, MF_STRING, 3, &HSTRING::from(city.replace('&', "&&")))?;
            AppendMenuW(m, MF_SEPARATOR, 0, None)?;
            AppendMenuW(m, tick(self.set.winter_snow), 4, w!("Light snow on dry winter days"))?;
            AppendMenuW(m, tick(self.set.snowballs), 10, w!("Snowballs: hold and drag along the taskbar"))?;
            AppendMenuW(m, tick(self.set.warm), 5, w!("Warm the screen at night"))?;
            AppendMenuW(m, tick(self.set.wallpaper), 6, w!("Wallpaper follows the sky"))?;
            AppendMenuW(m, tick(self.set.hide_capture), 7, w!("Hide from screenshots and screen sharing"))?;
            AppendMenuW(m, tick(autostart()), 8, w!("Start with Windows"))?;
            AppendMenuW(m, MF_SEPARATOR, 0, None)?;
            AppendMenuW(m, MF_STRING, 9, w!("Quit"))?;
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = SetForegroundWindow(self.hwnd);
            let pick = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, 0, self.hwnd, None).0 as usize;
            let _ = DestroyMenu(m);
            match pick {
                1 => { self.paused = !self.paused; self.pause_until = None }
                2 => { self.paused = true; self.pause_until = Some(Instant::now() + Duration::from_secs(3600)) }
                3 => self.ask_city()?,
                4 => self.set.winter_snow = !self.set.winter_snow,
                5 => self.set.warm = !self.set.warm,
                6 => { self.set.wallpaper = !self.set.wallpaper; if !self.set.wallpaper { self.restore_wall() } }
                7 => { self.set.hide_capture = !self.set.hide_capture; self.apply_capture() }
                8 => set_autostart(!autostart()),
                9 => return self.quit(),
                10 => self.set.snowballs = !self.set.snowballs,
                100..=103 => self.set.level = pick - 100,
                200..=206 => self.set.scene = pick - 200,
                _ => return Ok(()),
            }
            self.set.save(&self.dir);
        }
        Ok(())
    }

    fn apply_capture(&self) {
        let _ = unsafe { SetWindowDisplayAffinity(self.hwnd, if self.set.hide_capture { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
    }

    fn ask_city(&self) -> Result<()> {
        unsafe {
            if let Ok(h) = FindWindowW(CITY, None) { let _ = SetForegroundWindow(h); return Ok(()) }
            let inst = GetModuleHandleW(None)?;
            let k = |v: i32| (v as f32 * self.scale) as i32;
            let (sw, sh) = size(self.screen);
            let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_DLGMODALFRAME, CITY, w!("Outside"), WS_CAPTION | WS_SYSMENU | WS_POPUP, (sw - k(400)) / 2, (sh - k(190)) / 2, k(400), k(190), None, None, inst, None)?;
            let mut nm = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
            let _ = SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS.0, nm.cbSize, Some(&mut nm as *mut _ as _), 0, (96.0 * self.scale) as u32);
            let font = CreateFontIndirectW(&nm.lfMessageFont);
            let add = |class: PCWSTR, text: PCWSTR, style: u32, r: [i32; 4], id: isize| -> Result<HWND> {
                let c = CreateWindowExW(WINDOW_EX_STYLE(0), class, text, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style), k(r[0]), k(r[1]), k(r[2]), k(r[3]), h, HMENU(id as _), inst, None)?;
                SendMessageW(c, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
                Ok(c)
            };
            add(w!("STATIC"), w!("Which city are you in? It is sent only to open-meteo.com, to look up the weather. Leave it empty to turn this off."), 0, [18, 14, 350, 40], 11)?;
            let name = self.set.place.as_ref().map_or(String::new(), |p| p.name.split(',').next().unwrap_or("").into());
            let edit = add(w!("EDIT"), PCWSTR(HSTRING::from(name).as_ptr()), WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32, [18, 64, 350, 26], 10)?;
            add(w!("BUTTON"), w!("Save"), WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32, [188, 104, 86, 30], 1)?;
            add(w!("BUTTON"), w!("Cancel"), WS_TABSTOP.0, [282, 104, 86, 30], 2)?;
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetForegroundWindow(h);
            let _ = SetFocus(edit);
        }
        Ok(())
    }

    fn run(&mut self) -> Result<()> {
        let start = Instant::now();
        let (mut last, mut slow, mut scan) = (Instant::now(), None::<Instant>, None::<Instant>);
        let (mut hidden, mut resting) = (true, false);
        let mut quads: Vec<Quad> = Vec::with_capacity(MAX);
        let mut o = resolve(&self.set, None);
        let mut battery = false;
        let mut busy = false;
        loop {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT { return Ok(()) }
                    if let Ok(c) = FindWindowW(CITY, None) { if IsDialogMessageW(c, &m).as_bool() { continue } }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            let events = EVENTS.take();
            if !events.is_empty() { slow = None }
            for e in events { self.event(e)? }
            if !unsafe { IsWindow(self.hwnd) }.as_bool() { continue } // quitting

            // Once a second: weather, sun, wallpaper, power, full-screen apps.
            if slow.map_or(true, |t| t.elapsed().as_millis() >= 1000) {
                slow = Some(Instant::now());
                if self.pause_until.is_some_and(|t| Instant::now() > t) { (self.paused, self.pause_until) = (false, None) }
                let real = *self.weather.lock().unwrap();
                if wall::STEP_ASIDE.swap(false, Relaxed) {
                    self.set.wallpaper = false;
                    self.painted = None;
                    self.set.save(&self.dir);
                }
                o = resolve(&self.set, real);
                // Give the first weather report a moment, so the wallpaper is not painted twice.
                if self.set.place.is_none() || real.is_some() || start.elapsed().as_secs() > 10 { self.paint_wall(&o) }
                self.update_tip(&o, real)?;
                let mut p = SYSTEM_POWER_STATUS::default();
                let _ = unsafe { GetSystemPowerStatus(&mut p) };
                battery = p.ACLineStatus == 0;
                busy = full_screen(self.screen) || (battery && (p.SystemStatusFlag == 1 || p.BatteryLifePercent < 20));
                if !busy { let _ = unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING) }; }
            }
            if self.paused || busy {
                if !hidden { hidden = true; let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) }; self.gpu.rest() }
                unsafe { MsgWaitForMultipleObjectsEx(None, 1000, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
                last = Instant::now();
                continue;
            }

            // Watch windows closely only while something is being dragged.
            let held = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
            if scan.map_or(true, |t| t.elapsed().as_millis() >= if held { 15 } else { 250 }) {
                scan = Some(Instant::now());
                self.sim.set_ledges(ledges(self.screen, self.scale));
            }
            let mut c = POINT::default();
            let _ = unsafe { GetCursorPos(&mut c) };
            let world = World {
                kind: o.falling.kind, power: o.falling.power, wind: o.falling.wind, cold: o.falling.temp < 1.0, season: o.season, sun: o.sun, idle: idle_secs(),
                level: LEVELS[self.set.level].1, warm_night: self.set.warm,
                cursor: ((c.x - self.screen.left) as f32 / self.scale, (c.y - self.screen.top) as f32 / self.scale),
                held, snowballs: self.set.snowballs,
            };
            let dt = last.elapsed().as_secs_f32();
            last = Instant::now();
            self.sim.step(dt, &world);
            self.sim.quads(&world, self.scale, &mut quads);
            let quiet = self.sim.quiet(&world);
            let fps = if battery { 30.0 } else if world.idle > 20.0 { 60.0 } else { 40.0 };
            let every = if quiet { 0 } else { (self.hz / fps).round().clamp(1.0, 4.0) as u32 };
            if self.gpu.draw(&quads, start.elapsed().as_secs_f32()).and_then(|_| self.gpu.present(every)).is_err() {
                // The graphics driver restarted.
                std::thread::sleep(Duration::from_millis(500));
                self.renew()?;
            }
            if hidden { hidden = false; let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) }; }
            if quiet {
                if !resting { self.gpu.rest() }
                unsafe { MsgWaitForMultipleObjectsEx(None, 1000, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
            }
            resting = quiet;
        }
    }
}

fn say(text: &'static str) {
    std::thread::spawn(move || unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Outside"), MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND) });
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: PCWSTR = w!("Outside");
fn autostart() -> bool { unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, RUN_NAME, RRF_RT_REG_SZ, None, None, None).is_ok() } }
fn set_autostart(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = env::current_exe() else { return };
            let v: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, RUN_NAME, REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, RUN_NAME);
        }
    }
}

fn tray(hwnd: HWND, op: NOTIFY_ICON_MESSAGE, tip: &str) -> Result<()> {
    unsafe {
        let icon = LoadImageW(GetModuleHandleW(None)?, PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_SHARED)?;
        let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: WM_TRAY, hIcon: HICON(icon.0), ..Default::default() };
        for (i, c) in tip.encode_utf16().take(127).enumerate() { d.szTip[i] = c }
        let _ = Shell_NotifyIconW(op, &d); // Explorer may not be up yet at sign-in
    }
    Ok(())
}

fn start() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        #[cfg(feature = "snapshot")]
        if let Some(d) = env::args().skip_while(|a| a != "--snapshot").nth(1) { return snapshot(d.into()) }

        if setup::handled()? { return Ok(()) }
        let _only = CreateMutexW(None, false, w!("Outside.Single"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS { say("Outside is already running. Look for its icon beside the clock."); std::thread::sleep(Duration::from_secs(6)); return Ok(()) }
        let dir = PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join("Outside");
        let _ = fs::create_dir_all(dir.join("wallpapers"));
        let inst = GetModuleHandleW(None)?;
        let icon = LoadIconW(inst, PCWSTR(1 as _))?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: CLASS, hIcon: icon, ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(city_proc), hInstance: inst.into(), lpszClassName: CITY, hIcon: icon, hCursor: LoadCursorW(None, IDC_ARROW)?, hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as _), ..Default::default() });
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        let (screen, scale, hz) = measure();
        let (sw, sh) = size(screen);
        let hwnd = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, w!("Outside"), WS_POPUP, screen.left, screen.top, sw, sh, None, None, inst, None)?;
        // Tells the shell this full-size window is not a full-screen app.
        let _ = SetPropW(hwnd, w!("NonRudeHWND"), HANDLE(1 as _));
        let set = Settings::load(&dir);
        let (weather, ask) = sky::spawn();
        if set.place.is_some() { let _ = ask.send(set.place.clone()); }
        let mut app = App {
            hwnd, gpu: Gpu::new(Some(hwnd), sw as u32, sh as u32)?, sim: Sim::new(sw as f32 / scale, sh as f32 / scale), set, wall: wall::spawn(dir.clone()), dir,
            weather, ask, screen, scale, hz, paused: false, pause_until: None, tip: "Outside".into(), painted: None,
        };
        app.apply_capture();
        tray(hwnd, NIM_ADD, "Outside")?;
        let _ = RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'O' as u32);
        app.run()
    }
}

fn main() {
    if let Err(e) = start() {
        unsafe { MessageBoxW(None, &HSTRING::from(format!("Outside had to close.\n\n{e}")), w!("Outside"), MB_ICONERROR) };
    }
}

/// Renders the overlay for several scenes as raw BGRA, plus the matching wallpapers.
#[cfg(feature = "snapshot")]
fn snapshot(dir: PathBuf) -> Result<()> {
    let g = Gpu::new(None, 1920, 1080)?;
    let ledge = |id, x: f32, y: f32, w: f32| Ledge { id, x, y, w, open: vec![true; (w / CELL) as usize], bar: y > 1000.0 };
    let mut report = String::new();
    for (name, kind, idle, sun, season) in [
        ("1-snow-working", Kind::Snow, 0.0, 20.0, Season::Winter), ("2-snow-idle-night", Kind::Snow, 300.0, -30.0, Season::Winter), ("3-rain-idle", Kind::Rain, 300.0, 15.0, Season::Summer),
        ("4-fog", Kind::Fog, 100.0, 8.0, Season::Autumn), ("5-petals", Kind::Clear, 100.0, 1.0, Season::Spring), ("6-fireflies", Kind::Clear, 100.0, -20.0, Season::Summer),
    ] {
        let w = World { kind, power: 0.6, wind: 2.0, cold: false, season, sun, idle, level: 1.0, warm_night: false, cursor: (300.0, 1045.0), held: false, snowballs: true };
        let mut s = Sim::new(1920.0, 1080.0);
        s.set_ledges(vec![ledge(1, 260.0, 220.0, 1000.0), ledge(2, 0.0, 1032.0, 1920.0)]);
        s.fill(&w);
        let t = Instant::now();
        for _ in 0..4000 { s.step(0.025, &w) }
        let mut w = World { held: true, ..w };
        if kind == Kind::Snow { s.put_snowman(1500.0, 1000.0) }
        for _ in 0..100 { w.cursor.0 += 9.0; s.step(0.025, &w) }
        let mut q = vec![];
        s.quads(&w, 1.0, &mut q);
        report += &format!("{name}: {} quads, step {:.3} ms\n", q.len(), t.elapsed().as_secs_f64() * 1000.0 / 4000.0);
        g.draw(&q, 40.0)?;
        fs::write(dir.join(format!("{name}.raw")), g.read()?).unwrap();
        fs::write(dir.join(format!("{name}.bmp")), paint::bmp(1920, 1080, &paint::Look { alt: sun, rising: false, moon: sky::moon(sky::unix_now()), kind, season, snow: season == Season::Winter })).unwrap();
    }
    fs::write(dir.join("report.txt"), report).unwrap();
    Ok(())
}
