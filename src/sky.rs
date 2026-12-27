//! What it is like outside: sun, moon, season and weather.
use std::f64::consts::TAU;
use std::sync::{mpsc::{channel, RecvTimeoutError, Sender}, Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::{h, w, Result, HSTRING, PCWSTR};
use windows::Data::Json::JsonObject;
use windows::Win32::Networking::WinHttp::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Clear, Cloudy, Fog, Rain, Storm, Snow }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Season { Winter, Spring, Summer, Autumn }

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Weather { pub kind: Kind, /** 0..1 */ pub power: f32, /** m/s, positive blows right */ pub wind: f32, pub temp: f32 }

#[derive(Clone, PartialEq, Debug)]
pub struct Place { pub name: String, pub lat: f64, pub lon: f64 }

pub fn unix_now() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() }

/// Sun height above the horizon in degrees, and whether it is still climbing.
pub fn sun(unix: f64, lat: f64, lon: f64) -> (f32, bool) {
    let d = unix / 86400.0 + 2440587.5 - 2451545.0;
    let g = (357.529 + 0.98560028 * d).to_radians();
    let l = (280.459 + 0.98564736 * d + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let e = (23.439 - 0.00000036 * d).to_radians();
    let (dec, ra) = ((e.sin() * l.sin()).asin(), (e.cos() * l.sin()).atan2(l.cos()));
    let sidereal = (280.46062 + 360.98564737 * d + lon).to_radians();
    let ha = (sidereal - ra).rem_euclid(TAU);
    let alt = (lat.to_radians().sin() * dec.sin() + lat.to_radians().cos() * dec.cos() * ha.cos()).asin();
    (alt.to_degrees() as f32, ha > TAU / 2.0)
}

/// 0 new, 0.25 first quarter, 0.5 full, 0.75 last quarter.
pub fn moon(unix: f64) -> f32 { ((unix - 947_182_440.0) / 86400.0 / 29.530588853).rem_euclid(1.0) as f32 }

pub fn season(month: u16, lat: f64) -> Season {
    let m = if lat < 0.0 { (month + 5) % 12 + 1 } else { month };
    match m { 12 | 1 | 2 => Season::Winter, 3..=5 => Season::Spring, 6..=8 => Season::Summer, _ => Season::Autumn }
}

/// WMO weather code to what we draw.
fn classify(code: u32) -> (Kind, f32) {
    match code {
        0 | 1 => (Kind::Clear, 0.0),
        2 => (Kind::Cloudy, 0.4),
        3 => (Kind::Cloudy, 0.9),
        45 | 48 => (Kind::Fog, 0.8),
        51 | 56 | 61 | 80 => (Kind::Rain, 0.35),
        53 | 57 | 63 | 66 | 81 => (Kind::Rain, 0.65),
        55 | 65 | 67 | 82 => (Kind::Rain, 1.0),
        71 | 77 | 85 => (Kind::Snow, 0.4),
        73 => (Kind::Snow, 0.7),
        75 | 86 => (Kind::Snow, 1.0),
        95..=99 => (Kind::Storm, 1.0),
        _ => (Kind::Cloudy, 0.5),
    }
}

fn get(host: PCWSTR, path: &str) -> Result<String> {
    unsafe {
        struct H(*mut core::ffi::c_void);
        impl Drop for H { fn drop(&mut self) { let _ = unsafe { WinHttpCloseHandle(self.0) }; } }
        let ok = |p: *mut core::ffi::c_void| if p.is_null() { Err(windows::core::Error::from_win32()) } else { Ok(H(p)) };
        let s = ok(WinHttpOpen(w!("Outside/0.1"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 8000, 8000, 8000, 8000)?;
        let c = ok(WinHttpConnect(s.0, host, INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let r = ok(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let mut all = vec![];
        loop {
            let (mut buf, mut n) = ([0u8; 4096], 0);
            WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n)?;
            if n == 0 || all.len() > 1 << 20 { break }
            all.extend_from_slice(&buf[..n as usize]);
        }
        Ok(String::from_utf8_lossy(&all).into_owned())
    }
}

pub fn find_place(name: &str) -> Result<Option<Place>> {
    let q: String = name.trim().bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let j = JsonObject::Parse(&HSTRING::from(get(w!("geocoding-api.open-meteo.com"), &format!("/v1/search?name={q}&count=1&format=json"))?))?;
    let Ok(list) = j.GetNamedArray(h!("results")) else { return Ok(None) };
    let Ok(p) = list.GetObjectAt(0) else { return Ok(None) };
    let country = p.GetNamedString(h!("country")).map(|s| s.to_string()).unwrap_or_default();
    let name = [p.GetNamedString(h!("name"))?.to_string(), country].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    Ok(Some(Place { name, lat: p.GetNamedNumber(h!("latitude"))?, lon: p.GetNamedNumber(h!("longitude"))? }))
}

fn fetch(p: &Place) -> Result<Weather> {
    // Two decimals is about a kilometre: enough for weather.
    let path = format!("/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,weather_code,wind_speed_10m,wind_direction_10m&wind_speed_unit=ms", p.lat, p.lon);
    let c = JsonObject::Parse(&HSTRING::from(get(w!("api.open-meteo.com"), &path)?))?.GetNamedObject(h!("current"))?;
    let (kind, power) = classify(c.GetNamedNumber(h!("weather_code"))? as u32);
    // Direction says where the wind comes from; we need its push to the right.
    let from = c.GetNamedNumber(h!("wind_direction_10m"))?.to_radians();
    Ok(Weather { kind, power, wind: (c.GetNamedNumber(h!("wind_speed_10m"))? * -from.sin()) as f32, temp: c.GetNamedNumber(h!("temperature_2m"))? as f32 })
}

pub type Shared = Arc<Mutex<Option<Weather>>>;

/// Keeps the weather for the last place sent to it up to date.
pub fn spawn() -> (Shared, Sender<Option<Place>>) {
    let shared: Shared = Default::default();
    let (tx, rx) = channel::<Option<Place>>();
    let out = shared.clone();
    std::thread::spawn(move || {
        let (mut place, mut wait) = (None, Duration::from_secs(86400));
        loop {
            match rx.recv_timeout(wait) {
                Ok(p) => { place = p; *out.lock().unwrap() = None }
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
            wait = Duration::from_secs(86400);
            if let Some(p) = &place {
                match fetch(p) {
                    Ok(w) => { *out.lock().unwrap() = Some(w); wait = Duration::from_secs(20 * 60) }
                    Err(_) => wait = Duration::from_secs(120), // offline: keep the last weather and retry
                }
            }
        }
    });
    (shared, tx)
}

#[cfg(test)]
mod tests {
    use super::*;
    // 2024-06-21 12:00 UTC, near the June solstice.
    const JUNE: f64 = 1_718_971_200.0;

    #[test]
    fn sun_is_where_it_should_be() {
        assert!((sun(JUNE, 51.5, 0.0).0 - 61.9).abs() < 0.6); // London noon: 90 - 51.5 + 23.4
        assert!((sun(JUNE + 43200.0, 51.5, 0.0).0 + 15.1).abs() < 0.6); // midnight
        assert!(sun(JUNE - 21600.0, 51.5, 0.0).1 && !sun(JUNE + 21600.0, 51.5, 0.0).1);
    }
    #[test]
    fn moon_phases() {
        assert!((moon(1_706_205_240.0) - 0.5).abs() < 0.03); // full, 2024-01-25
        let new = moon(1_712_600_460.0); // new, 2024-04-08 eclipse
        assert!(new < 0.03 || new > 0.97);
    }
    #[test]
    fn seasons_flip_south_of_the_equator() {
        assert_eq!(season(12, 28.0), Season::Winter);
        assert_eq!(season(12, -33.0), Season::Summer);
        assert_eq!(season(7, -33.0), Season::Winter);
        assert_eq!(season(10, 50.0), Season::Autumn);
    }
    #[test]
    fn weather_codes() {
        assert_eq!(classify(0).0, Kind::Clear);
        assert_eq!(classify(75), (Kind::Snow, 1.0));
        assert_eq!(classify(63).0, Kind::Rain);
        assert_eq!(classify(95).0, Kind::Storm);
    }
}

/// Talks to the real service: cargo test -- --ignored
#[cfg(test)]
#[test]
#[ignore]
fn live_weather() {
    let p = find_place("London").unwrap().unwrap();
    assert!((p.lat - 51.5).abs() < 0.3 && p.name.starts_with("London"));
    let w = fetch(&p).unwrap();
    println!("{} {w:?}", p.name);
    assert!((-40.0..50.0).contains(&w.temp));
    assert_eq!(find_place("zzqqxxyyzz").unwrap(), None);
}
