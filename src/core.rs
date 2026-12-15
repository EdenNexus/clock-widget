//! Everything that fetches data: one small background thread per source, each writing its latest
//! answer into a shared slot. The UI never waits on any of them; it just reads the slots.
use crate::config as cfg;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const NO_WINDOW: u32 = 0x0800_0000;
pub const NEW_CONSOLE: u32 = 0x0000_0010;

pub fn now_f() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn sleep(s: f64) {
    std::thread::sleep(Duration::from_secs_f64(s.max(0.01)));
}

fn lower_priority() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
    unsafe {
        SetThreadPriority(GetCurrentThread(), -1); // BELOW_NORMAL: never competes with your apps
    }
}

fn spawn<F: FnOnce() + Send + 'static>(f: F) {
    std::thread::spawn(move || {
        lower_priority();
        f();
    });
}

fn get_json(url: &str) -> Result<Value, String> {
    ureq::get(url)
        .set("User-Agent", "desktop-clock-widget")
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|e| e.to_string())?
        .into_json::<Value>()
        .map_err(|e| e.to_string())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---------------------------------------------------------------- shared slots
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct WeatherData {
    pub hourly: Vec<f64>,
    pub now: f64,
    pub city: String,
    pub temp: f64,
    pub feels: f64,
    pub humidity: f64,
    pub wind: f64,
    pub code: i64,
    pub hi: f64,
    pub lo: f64,
    pub fetched: f64,
    pub sunrise: String,
    pub sunset: String,
}
#[derive(Clone, Default)]
pub struct Weather {
    pub data: Option<WeatherData>,
    pub error: Option<String>,
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct Crypto {
    pub data: Vec<(String, f64, f64)>,
    pub fetched: f64,
    pub error: Option<String>,
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct Verse {
    pub data: HashMap<String, (String, String)>, // lang -> (text, reference)
    pub error: Option<String>,
    pub lang: String,
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct CheckResult {
    pub up: bool,
    pub ms: Option<i64>,
    pub cert: Option<i64>,
}
#[derive(Clone, Default)]
pub struct Servers {
    pub results: HashMap<String, CheckResult>,
    pub updated: f64,
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct BotRow {
    pub state: String,
    pub up_s: Option<i64>,
}
#[derive(Clone, Default)]
pub struct Bots {
    pub rows: HashMap<String, BotRow>,
    pub error: Option<String>,
    pub updated: f64,
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct Procs {
    pub rows: Vec<(String, f64, u64, u32)>, // name, cpu %, working set, count
    pub cpu: f64,
    pub ram: f64,
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct Media {
    pub data: Option<MediaInfo>,
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub status: String,
    pub app: String,
}
#[derive(Clone, Default)]
pub struct Battery {
    pub pct: f64,
    pub plugged: bool,
    pub secs: i64,
}
#[derive(Clone, Default)]
pub struct Wifi {
    pub ssid: String,
    pub signal: i64,
    pub band: String,
}
#[derive(Clone, Default)]
pub struct Sys {
    pub battery: Option<Battery>,
    pub wifi: Option<Wifi>,
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct BtDevice {
    pub name: String,
    pub connected: bool,
    pub battery: Option<i64>,
}
#[derive(Clone, Default)]
pub struct Devices {
    pub data: Option<(Vec<BtDevice>, Vec<(String, f64)>)>, // bluetooth, usb (name, free bytes)
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct Screen {
    pub date: String,
    pub total: i64,
    pub apps: HashMap<String, i64>,
    pub titles: HashMap<String, HashMap<String, i64>>,
    pub active: bool,
}
#[derive(Clone, Default)]
pub struct Net {
    pub down: Vec<f64>,
    pub up: Vec<f64>,
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct Disks {
    pub rows: Vec<(String, u64, u64, u64)>, // name, total, used, free
    pub version: u64,
}
#[derive(Clone, Default)]
pub struct Ctl {
    pub vol: Option<i32>,
    pub mute: bool,
    pub bri: Option<i32>,
    pub pending_vol: Option<i32>,
    pub pending_mute: Option<bool>,
    pub pending_bri: Option<i32>,
    pub dragging: bool,
    pub version: u64,
}

pub struct St {
    pub weather: Mutex<Weather>,
    pub crypto: Mutex<Crypto>,
    pub verse: Mutex<Verse>,
    pub servers: Mutex<Servers>,
    pub bots: Mutex<Bots>,
    pub procs: Mutex<Procs>,
    pub media: Mutex<Media>,
    pub sys: Mutex<Sys>,
    pub devices: Mutex<Devices>,
    pub screen: Mutex<Screen>,
    pub net: Mutex<Net>,
    pub disks: Mutex<Disks>,
    pub ctl: Mutex<Ctl>,
    pub clip_inbox: Mutex<Vec<String>>,
    pub media_tx: Mutex<Option<Sender<String>>>,
}

pub fn st() -> &'static St {
    static S: OnceLock<St> = OnceLock::new();
    S.get_or_init(|| St {
        weather: Default::default(),
        crypto: Default::default(),
        verse: Default::default(),
        servers: Default::default(),
        bots: Default::default(),
        procs: Default::default(),
        media: Default::default(),
        sys: Default::default(),
        devices: Default::default(),
        screen: Default::default(),
        net: Default::default(),
        disks: Default::default(),
        ctl: Default::default(),
        clip_inbox: Default::default(),
        media_tx: Default::default(),
    })
}

/// Start every worker whose card is switched on (the shared ones start once).
pub fn start_workers(on: &dyn Fn(&str) -> bool) {
    let any = |keys: &[&str]| keys.iter().any(|k| on(k));
    {
        let lang = cfg::s("verse.language", "en");
        st().verse.lock().unwrap().lang = if lang == "ml" { "ml".into() } else { "en".into() };
    }
    spawn(weather_worker); // the weather card, the sun card and the calendar column all use it
    if on("processes") {
        spawn(proc_worker);
    }
    if on("music") {
        spawn(media_worker);
    }
    if any(&["battery", "wifi"]) {
        spawn(sys_worker);
    }
    if on("clipboard") {
        spawn(clip_worker);
    }
    if on("screen_time") {
        spawn(screen_worker);
    }
    if on("devices") {
        spawn(devices_worker);
    }
    if on("crypto") {
        spawn(crypto_worker);
    }
    if on("sound_brightness") {
        spawn(ctl_worker);
    }
    if on("verse") && !cfg::s("verse.api_url", "").is_empty() {
        spawn(verse_worker);
    }
    if any(&["servers", "sites"]) {
        spawn(servers_worker);
    }
    if on("disks") {
        spawn(disks_worker);
    }
    if on("network") {
        spawn(net_worker);
    }
    if on("bots") && !cfg::s("bots.ssh_host", "").is_empty() && !cfg::arr("bots.items").is_empty() {
        spawn(bots_worker);
    }
}

// ---------------------------------------------------------------- weather
pub fn wmo(code: i64) -> &'static str {
    match code {
        0 => "Clear sky",
        1 => "Mainly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 => "Fog",
        48 => "Rime fog",
        51 => "Light drizzle",
        53 => "Drizzle",
        55 => "Heavy drizzle",
        56 | 57 => "Freezing drizzle",
        61 => "Light rain",
        63 => "Rain",
        65 => "Heavy rain",
        66 | 67 => "Freezing rain",
        71 => "Light snow",
        73 => "Snow",
        75 => "Heavy snow",
        77 => "Snow grains",
        80 | 81 => "Rain showers",
        82 => "Violent showers",
        85 | 86 => "Snow showers",
        95 => "Thunderstorm",
        96 | 99 => "Thunderstorm, hail",
        _ => "-",
    }
}

fn location() -> Result<(String, f64, f64), String> {
    let (lat, lon) = (cfg::get("weather.latitude"), cfg::get("weather.longitude"));
    if let (Some(a), Some(o)) = (lat.as_f64(), lon.as_f64()) {
        return Ok((cfg::s("weather.city", "Here"), a, o));
    }
    let g = get_json("https://ipwho.is/")?;
    if g["success"].as_bool() != Some(true) {
        return Err("could not work out location".into());
    }
    let city = g["city"].as_str().unwrap_or("Here").to_string();
    let (a, o) = (g["latitude"].as_f64().unwrap_or(0.0), g["longitude"].as_f64().unwrap_or(0.0));
    cfg::set("weather.city", json!(city));
    cfg::set("weather.latitude", json!(a));
    cfg::set("weather.longitude", json!(o));
    Ok((city, a, o))
}

fn fetch_weather() -> Result<WeatherData, String> {
    let (city, lat, lon) = location()?;
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m\
         &hourly=temperature_2m&daily=temperature_2m_max,temperature_2m_min,sunrise,sunset\
         &timezone=auto&forecast_days=1"
    );
    let j = get_json(&url)?;
    let cur = &j["current"];
    let day = &j["daily"];
    let time = cur["time"].as_str().ok_or("no time")?;
    let hh: f64 = time.get(11..13).and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let mm: f64 = time.get(14..16).and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let hourly: Vec<f64> = j["hourly"]["temperature_2m"]
        .as_array()
        .map(|a| a.iter().take(24).filter_map(|v| v.as_f64()).collect())
        .unwrap_or_default();
    let f = |v: &Value| v.as_f64().unwrap_or(0.0);
    Ok(WeatherData {
        hourly,
        now: hh + mm / 60.0,
        city,
        temp: f(&cur["temperature_2m"]),
        feels: f(&cur["apparent_temperature"]),
        humidity: f(&cur["relative_humidity_2m"]),
        wind: f(&cur["wind_speed_10m"]),
        code: cur["weather_code"].as_i64().unwrap_or(0),
        hi: f(&day["temperature_2m_max"][0]),
        lo: f(&day["temperature_2m_min"][0]),
        fetched: now_f(),
        sunrise: day["sunrise"][0].as_str().unwrap_or("").to_string(),
        sunset: day["sunset"][0].as_str().unwrap_or("").to_string(),
    })
}

fn weather_worker() {
    let cache = cfg::file("weather_cache.json");
    if let Ok(t) = std::fs::read_to_string(&cache) {
        if let Ok(d) = serde_json::from_str::<WeatherData>(&t) {
            let mut w = st().weather.lock().unwrap();
            w.data = Some(d);
            w.version += 1;
        }
    }
    let every = cfg::f("weather.refresh_seconds", 3600.0);
    loop {
        let mut delay = every;
        match fetch_weather() {
            Ok(d) => {
                let _ = std::fs::write(&cache, serde_json::to_string(&d).unwrap_or_default());
                let mut w = st().weather.lock().unwrap();
                w.data = Some(d);
                w.error = None;
                w.version += 1;
            }
            Err(e) => {
                let mut w = st().weather.lock().unwrap();
                w.error = Some(e);
                w.version += 1;
                delay = 300.0;
            }
        }
        sleep(delay);
    }
}

// ---------------------------------------------------------------- processes (CPU / RAM)
#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, buf: *mut core::ffi::c_void, len: u32, ret: *mut u32) -> i32;
}

/// {pid: (name, cpu time in 100 ns, working set bytes)} for every process from one Windows call.
fn process_snapshot() -> Result<HashMap<u64, (String, i64, u64)>, i32> {
    let mut size: usize = 1 << 20;
    let mut buf: Vec<u8>;
    loop {
        buf = vec![0u8; size];
        let mut need: u32 = 0;
        let status = unsafe { NtQuerySystemInformation(5, buf.as_mut_ptr() as *mut _, size as u32, &mut need) };
        if status == -1073741820 {
            size = need as usize + (1 << 16);
            continue;
        }
        if status != 0 {
            return Err(status);
        }
        break;
    }
    let mut out = HashMap::new();
    let mut off = 0usize;
    loop {
        unsafe {
            let p = buf.as_ptr().add(off);
            let next = std::ptr::read_unaligned(p as *const u32) as usize;
            let user = std::ptr::read_unaligned(p.add(40) as *const i64);
            let kernel = std::ptr::read_unaligned(p.add(48) as *const i64);
            let nlen = std::ptr::read_unaligned(p.add(56) as *const u16) as usize;
            let nptr = std::ptr::read_unaligned(p.add(64) as *const u64) as *const u16;
            let pid = std::ptr::read_unaligned(p.add(80) as *const u64);
            let ws = std::ptr::read_unaligned(p.add(144) as *const u64);
            let name = if !nptr.is_null() && nlen > 0 {
                String::from_utf16_lossy(std::slice::from_raw_parts(nptr, nlen / 2))
            } else {
                "System Idle Process".to_string()
            };
            out.insert(pid, (name, user + kernel, ws));
            if next == 0 {
                break;
            }
            off += next;
        }
    }
    Ok(out)
}

fn cpu_times() -> (u64, u64) {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let (mut i, mut k, mut u) = (FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }, FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }, FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 });
    unsafe { GetSystemTimes(&mut i, &mut k, &mut u) };
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    (ft(i), ft(k) + ft(u)) // idle, total (kernel time already includes idle)
}

fn ram_percent() -> f64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    unsafe { GlobalMemoryStatusEx(&mut m) };
    m.dwMemoryLoad as f64
}

fn proc_worker() {
    let every = cfg::f("processes.refresh_seconds", 2.0);
    let nrows = cfg::i("processes.rows", 5) as usize;
    let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
    let mut prev: Option<(HashMap<u64, (String, i64, u64)>, std::time::Instant)> = None;
    let mut prev_cpu = cpu_times();
    loop {
        if let Ok(snap) = process_snapshot() {
            let now = std::time::Instant::now();
            if let Some((p, pt)) = &prev {
                let wall = now.duration_since(*pt).as_secs_f64().max(0.001);
                let mut groups: HashMap<String, (f64, u64, u32)> = HashMap::new();
                for (pid, (name, cpu_time, ws)) in &snap {
                    if *pid == 0 || name == "System Idle Process" || name == "Idle" {
                        continue;
                    }
                    let pct = match p.get(pid) {
                        Some(old) if old.0 == *name => (*cpu_time - old.1) as f64 / 1e7 / wall / ncpu * 100.0,
                        _ => 0.0,
                    };
                    let key = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(name).to_string();
                    let g = groups.entry(key).or_insert((0.0, 0, 0));
                    g.0 += pct.max(0.0);
                    g.1 += ws;
                    g.2 += 1;
                }
                let mut rows: Vec<_> = groups.into_iter().map(|(n, g)| (n, g.0, g.1, g.2)).collect();
                rows.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(b.2.cmp(&a.2)));
                rows.truncate(nrows);
                let cpu_now = cpu_times();
                let (di, dt) = (cpu_now.0.saturating_sub(prev_cpu.0), cpu_now.1.saturating_sub(prev_cpu.1));
                prev_cpu = cpu_now;
                let cpu = if dt > 0 { (100.0 * (1.0 - di as f64 / dt as f64)).clamp(0.0, 100.0) } else { 0.0 };
                let mut s = st().procs.lock().unwrap();
                s.rows = rows;
                s.cpu = cpu;
                s.ram = ram_percent();
                s.version += 1;
            }
            prev = Some((snap, now));
        }
        sleep(if prev.is_none() { 1.0 } else { every });
    }
}

// ---------------------------------------------------------------- battery + Wi-Fi
fn battery() -> Option<Battery> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        return None;
    }
    if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent == 255 {
        return None; // no battery
    }
    let plugged = s.ACLineStatus == 1;
    let secs = if plugged || s.BatteryLifeTime == u32::MAX { -1 } else { s.BatteryLifeTime as i64 };
    Some(Battery { pct: s.BatteryLifePercent as f64, plugged, secs })
}

fn wifi() -> Option<Wifi> {
    let out = std::process::Command::new("netsh")
        .args(["wlan", "show", "interfaces"])
        .creation_flags(NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let mut kv: HashMap<String, String> = HashMap::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(':') {
            kv.entry(k.trim().to_string()).or_insert_with(|| v.trim().to_string());
        }
    }
    if kv.get("State").map(|s| s.as_str()) != Some("connected") {
        return None;
    }
    Some(Wifi {
        ssid: kv.get("SSID").cloned().unwrap_or_default(),
        signal: kv.get("Signal").map(|s| s.trim_end_matches('%').parse().unwrap_or(0)).unwrap_or(0),
        band: kv.get("Band").cloned().unwrap_or_default(),
    })
}

fn sys_worker() {
    let every = cfg::f("battery_wifi.refresh_seconds", 5.0);
    loop {
        let (b, w) = (battery(), wifi());
        {
            let mut s = st().sys.lock().unwrap();
            s.battery = b;
            s.wifi = w;
            s.version += 1;
        }
        sleep(every);
    }
}

// ---------------------------------------------------------------- now playing (system media controls)
pub fn media_command(action: &str) {
    if let Some(tx) = st().media_tx.lock().unwrap().as_ref() {
        let _ = tx.send(action.to_string());
    }
}

fn read_media() -> Result<Option<MediaInfo>, windows::core::Error> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Mgr,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PS,
    };
    let mgr = Mgr::RequestAsync()?.get()?;
    let Ok(s) = mgr.GetCurrentSession() else { return Ok(None) };
    let p = s.TryGetMediaPropertiesAsync()?.get()?;
    let status = match s.GetPlaybackInfo()?.PlaybackStatus()? {
        PS::Playing => "Playing",
        PS::Paused => "Paused",
        PS::Stopped => "Stopped",
        PS::Opened => "Opened",
        PS::Changing => "Changing",
        _ => "Closed",
    };
    Ok(Some(MediaInfo {
        title: p.Title()?.to_string(),
        artist: p.Artist()?.to_string(),
        status: status.to_string(),
        app: s.SourceAppUserModelId()?.to_string(),
    }))
}

fn run_media_control(action: &str) {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Mgr;
    let _ = (|| -> Result<(), windows::core::Error> {
        let mgr = Mgr::RequestAsync()?.get()?;
        if let Ok(s) = mgr.GetCurrentSession() {
            match action {
                "toggle" => drop(s.TryTogglePlayPauseAsync()?.get()?),
                "next" => drop(s.TrySkipNextAsync()?.get()?),
                "prev" => drop(s.TrySkipPreviousAsync()?.get()?),
                _ => {}
            }
        }
        Ok(())
    })();
}

fn media_worker() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let (tx, rx): (Sender<String>, Receiver<String>) = channel();
    *st().media_tx.lock().unwrap() = Some(tx);
    let every = cfg::f("now_playing.refresh_seconds", 3.0);
    loop {
        if let Ok(info) = read_media() {
            let mut m = st().media.lock().unwrap();
            m.data = info;
            m.version += 1;
        }
        match rx.recv_timeout(Duration::from_secs_f64(every)) {
            Ok(action) => {
                run_media_control(&action);
                sleep(0.15);
            }
            Err(_) => {}
        }
    }
}

// ---------------------------------------------------------------- clipboard (text only, memory only)
fn clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut text = None;
        if IsClipboardFormatAvailable(13) != 0 {
            let h = GetClipboardData(13);
            if !h.is_null() {
                let p = GlobalLock(h) as *const u16;
                if !p.is_null() {
                    let mut n = 0;
                    while *p.add(n) != 0 {
                        n += 1;
                    }
                    text = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                    GlobalUnlock(h);
                }
            }
        }
        CloseClipboard();
        text
    }
}

pub fn set_clipboard_text(text: &str) {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    let w = wide(text);
    unsafe {
        for _ in 0..4 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                EmptyClipboard();
                let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
                if !h.is_null() {
                    let p = GlobalLock(h) as *mut u16;
                    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                    GlobalUnlock(h);
                    SetClipboardData(13, h);
                }
                CloseClipboard();
                return;
            }
            sleep(0.05);
        }
    }
}

fn clip_worker() {
    use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
    let mut seq: u32 = u32::MAX;
    loop {
        let now = unsafe { GetClipboardSequenceNumber() };
        if now != seq {
            seq = now;
            for _ in 0..4 {
                if let Some(t) = clipboard_text() {
                    if !t.trim().is_empty() {
                        st().clip_inbox.lock().unwrap().push(t);
                    }
                    break;
                }
                sleep(0.05);
            }
        }
        sleep(0.5);
    }
}

// ---------------------------------------------------------------- screen time
fn idle_seconds() -> f64 {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        GetLastInputInfo(&mut li);
        GetTickCount().wrapping_sub(li.dwTime) as f64 / 1000.0
    }
}

fn clean_title(title: &str) -> String {
    static MORE: OnceLock<regex::Regex> = OnceLock::new();
    static SPLIT: OnceLock<regex::Regex> = OnceLock::new();
    let more = MORE.get_or_init(|| regex::Regex::new(r"\s+and \d+ more pages?").unwrap());
    let split = SPLIT.get_or_init(|| regex::Regex::new(r"\s+[-\u{2013}\u{2014}]\s+").unwrap());
    let t = more.replace_all(title, "").trim().to_string();
    let mut parts: Vec<&str> = split.split(&t).collect();
    const TAIL: [&str; 12] = [
        "microsoft\u{200b} edge", "microsoft edge", "google chrome", "mozilla firefox", "brave", "opera",
        "personal", "work", "inprivate", "profile 1", "profile 2", "profile 3",
    ];
    while parts.len() > 1 && TAIL.contains(&parts[parts.len() - 1].trim().to_lowercase().as_str()) {
        parts.pop();
    }
    parts.join(" - ").trim().to_string()
}

fn foreground_app() -> Option<(String, String)> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        let file = path.rsplit('\\').next().unwrap_or("").to_string();
        let name = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(&file).to_string();
        let mut tb = [0u16; 512];
        let tn = GetWindowTextW(hwnd, tb.as_mut_ptr(), 512) as usize;
        let raw = String::from_utf16_lossy(&tb[..tn]);
        let lower = raw.to_lowercase();
        let title = if lower.contains("inprivate") || lower.contains("incognito") { String::new() } else { clean_title(&raw) };
        Some((name, title))
    }
}

fn screen_worker() {
    let file = cfg::file("screentime.json");
    let idle_limit = cfg::f("screen_time.idle_limit_seconds", 180.0);
    let ignore: Vec<(String, String)> = cfg::arr("screen_time.ignore")
        .iter()
        .filter_map(|v| v.as_str())
        .map(|s| match s.split_once(':') {
            Some((a, b)) => (a.trim().to_lowercase(), b.trim().to_lowercase()),
            None => (s.trim().to_lowercase(), String::new()),
        })
        .collect();
    let ignored = |app: &str, title: &str| ignore.iter().any(|(a, t)| *a == app.to_lowercase() && *t == title.trim().to_lowercase());
    let today = || chrono::Local::now().format("%Y-%m-%d").to_string();
    {
        let mut s = st().screen.lock().unwrap();
        s.date = today();
        if let Ok(t) = std::fs::read_to_string(&file) {
            if let Ok(v) = serde_json::from_str::<Value>(&t) {
                if v["date"].as_str() == Some(&s.date) {
                    s.total = v["total"].as_i64().unwrap_or(0);
                    if let Some(o) = v["apps"].as_object() {
                        for (k, x) in o {
                            s.apps.insert(k.clone(), x.as_i64().unwrap_or(0));
                        }
                    }
                    if let Some(o) = v["titles"].as_object() {
                        for (app, ts) in o {
                            let mut m = HashMap::new();
                            if let Some(ts) = ts.as_object() {
                                for (title, sec) in ts {
                                    m.insert(title.clone(), sec.as_i64().unwrap_or(0));
                                }
                            }
                            s.titles.insert(app.clone(), m);
                        }
                    }
                    // drop desktop time recorded before the ignore list existed
                    let apps: Vec<String> = s.titles.keys().cloned().collect();
                    for app in apps {
                        let titles: Vec<String> = s.titles[&app].keys().cloned().collect();
                        for title in titles {
                            if ignored(&app, &title) {
                                let sec = s.titles.get_mut(&app).and_then(|m| m.remove(&title)).unwrap_or(0);
                                s.total = (s.total - sec).max(0);
                                let e = s.apps.entry(app.clone()).or_insert(0);
                                *e = (*e - sec).max(0);
                            }
                        }
                        if s.titles[&app].is_empty() {
                            s.titles.remove(&app);
                        }
                        if s.apps.get(&app) == Some(&0) {
                            s.apps.remove(&app);
                        }
                    }
                }
            }
        }
    }
    let mut last_save = now_f();
    loop {
        {
            let mut s = st().screen.lock().unwrap();
            let t = today();
            if t != s.date {
                *s = Screen { date: t, ..Default::default() };
            }
            s.active = idle_seconds() < idle_limit;
            let mut fg = if s.active { foreground_app() } else { None };
            if let Some((a, t)) = &fg {
                if ignored(a, t) {
                    fg = None;
                    s.active = false;
                }
            }
            if s.active {
                s.total += 1;
                if let Some((app, title)) = fg {
                    if !["LockApp", "pythonw", "python", "clock_widget"].contains(&app.as_str()) {
                        *s.apps.entry(app.clone()).or_insert(0) += 1;
                        let seen = s.titles.entry(app.clone()).or_default();
                        *seen.entry(title).or_insert(0) += 1;
                        if seen.len() > 80 {
                            let mut v: Vec<_> = seen.iter().map(|(k, v)| (k.clone(), *v)).collect();
                            v.sort_by(|a, b| b.1.cmp(&a.1));
                            v.truncate(40);
                            *seen = v.into_iter().collect();
                        }
                    }
                }
            }
            if now_f() - last_save > 30.0 {
                last_save = now_f();
                let j = json!({"date": s.date, "total": s.total, "apps": s.apps, "titles": s.titles});
                let tmp = file.with_extension("json.tmp");
                if std::fs::write(&tmp, serde_json::to_string(&j).unwrap_or_default()).is_ok() {
                    let _ = std::fs::rename(&tmp, &file);
                }
            }
        }
        sleep(1.0);
    }
}

// ---------------------------------------------------------------- Bluetooth + USB (helper script)
fn devices_worker() {
    let script = cfg::file("devices_info.ps1");
    let every = cfg::f("devices.refresh_seconds", 60.0);
    loop {
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script)
            .creation_flags(NO_WINDOW)
            .output();
        if let Ok(o) = out {
            let text = String::from_utf8_lossy(&o.stdout).to_string();
            if let Some(line) = text.lines().rev().find(|l| l.trim_start().starts_with('{')) {
                if let Ok(v) = serde_json::from_str::<Value>(line) {
                    let list = |x: &Value| -> Vec<Value> {
                        match x {
                            Value::Array(a) => a.clone(),
                            Value::Null => vec![],
                            o => vec![o.clone()],
                        }
                    };
                    let bt = list(&v["bt"])
                        .iter()
                        .map(|b| BtDevice {
                            name: b["name"].as_str().unwrap_or("Bluetooth").to_string(),
                            connected: b["connected"].as_bool().unwrap_or(false),
                            battery: b["battery"].as_i64(),
                        })
                        .collect();
                    let usb = list(&v["usb"])
                        .iter()
                        .map(|u| (u["name"].as_str().unwrap_or("USB drive").to_string(), u["free"].as_f64().unwrap_or(0.0)))
                        .collect();
                    let mut d = st().devices.lock().unwrap();
                    d.data = Some((bt, usb));
                    d.version += 1;
                }
            }
        }
        sleep(every);
    }
}

// ---------------------------------------------------------------- crypto (Binance, CoinGecko backup)
fn fetch_crypto(coins: &[(String, String, String)]) -> Result<Vec<(String, f64, f64)>, String> {
    let syms: Vec<String> = coins.iter().map(|c| format!("\"{}\"", c.1)).collect();
    let url = format!("https://api.binance.com/api/v3/ticker/24hr?symbols=%5B{}%5D", syms.join(","));
    let primary = (|| -> Result<Vec<(String, f64, f64)>, String> {
        let rows = get_json(&url)?;
        let rows = rows.as_array().ok_or("bad reply")?;
        coins
            .iter()
            .map(|c| {
                let r = rows.iter().find(|r| r["symbol"].as_str() == Some(&c.1)).ok_or("missing coin")?;
                let p: f64 = r["lastPrice"].as_str().and_then(|s| s.parse().ok()).ok_or("bad price")?;
                let ch: f64 = r["priceChangePercent"].as_str().and_then(|s| s.parse().ok()).ok_or("bad change")?;
                Ok((c.0.clone(), p, ch))
            })
            .collect()
    })();
    if primary.is_ok() {
        return primary;
    }
    let ids: Vec<&str> = coins.iter().map(|c| c.2.as_str()).collect();
    let j = get_json(&format!(
        "https://api.coingecko.com/api/v3/simple/price?ids={}&vs_currencies=usd&include_24hr_change=true",
        ids.join(",")
    ))?;
    coins
        .iter()
        .map(|c| {
            let e = &j[&c.2];
            Ok((c.0.clone(), e["usd"].as_f64().ok_or("no price")?, e["usd_24h_change"].as_f64().unwrap_or(0.0)))
        })
        .collect()
}

pub fn coins() -> Vec<(String, String, String)> {
    cfg::arr("crypto.coins")
        .iter()
        .map(|c| {
            let g = |k: &str| c[k].as_str().unwrap_or("").to_string();
            (g("symbol"), g("binance"), g("coingecko"))
        })
        .collect()
}

fn crypto_worker() {
    let every = cfg::f("crypto.refresh_seconds", 60.0);
    let coins = coins();
    loop {
        let r = fetch_crypto(&coins);
        let failed;
        {
            let mut c = st().crypto.lock().unwrap();
            match r {
                Ok(d) => {
                    c.data = d;
                    c.fetched = now_f();
                    c.error = None;
                    failed = false;
                }
                Err(e) => {
                    c.error = Some(e);
                    failed = true;
                }
            }
            c.version += 1;
        }
        sleep(if failed { 30.0 } else { every });
    }
}

// ---------------------------------------------------------------- sound + brightness
fn ctl_worker() {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let get_ep = || -> Result<IAudioEndpointVolume, windows::core::Error> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
            dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
        }
    };
    let mut ep: Option<IAudioEndpointVolume> = None;
    let mut bri = BrightnessCtl::new();
    let mut last_bri = 0.0;
    loop {
        if ep.is_none() {
            ep = get_ep().ok();
        }
        let (pv, pm, pb, dragging) = {
            let mut c = st().ctl.lock().unwrap();
            (c.pending_vol.take(), c.pending_mute.take(), c.pending_bri.take(), c.dragging)
        };
        let mut ok = true;
        if let Some(e) = &ep {
            unsafe {
                if let Some(v) = pv {
                    ok &= e.SetMasterVolumeLevelScalar((v as f32 / 100.0).clamp(0.0, 1.0), std::ptr::null()).is_ok();
                }
                if let Some(m) = pm {
                    ok &= e.SetMute(m, std::ptr::null()).is_ok();
                }
            }
        }
        if let (Some(b), Some(ctl)) = (pb, bri.as_mut()) {
            ctl.set(b);
        }
        if !dragging {
            let mut changed = false;
            if let Some(e) = &ep {
                unsafe {
                    match (e.GetMasterVolumeLevelScalar(), e.GetMute()) {
                        (Ok(v), Ok(m)) => {
                            let vol = (v * 100.0).round() as i32;
                            let mut c = st().ctl.lock().unwrap();
                            if c.vol != Some(vol) || c.mute != m.as_bool() {
                                c.vol = Some(vol);
                                c.mute = m.as_bool();
                                changed = true;
                            }
                        }
                        _ => ok = false,
                    }
                }
            }
            if now_f() - last_bri > 5.0 || pb.is_some() {
                last_bri = now_f();
                let new = bri.as_mut().and_then(|b| b.get());
                let mut c = st().ctl.lock().unwrap();
                if c.bri != new {
                    c.bri = new;
                    changed = true;
                }
            }
            if changed {
                st().ctl.lock().unwrap().version += 1;
            }
        }
        if !ok {
            ep = None; // e.g. the audio device changed: look it up again
            sleep(1.0);
        }
        sleep(0.15);
    }
}

struct BrightnessCtl {
    wmi: wmi::WMIConnection,
}

#[derive(Deserialize)]
#[serde(rename = "WmiMonitorBrightness", rename_all = "PascalCase")]
struct BriRow {
    current_brightness: u8,
}
#[derive(Deserialize)]
#[serde(rename = "WmiMonitorBrightnessMethods", rename_all = "PascalCase")]
struct BriMethods {
    #[serde(rename = "__Path")]
    path: String,
}
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct BriSetIn {
    timeout: u32,
    brightness: u8,
}
#[derive(Deserialize)]
struct NoOut {}

impl BrightnessCtl {
    fn new() -> Option<Self> {
        let com = wmi::COMLibrary::new().ok()?;
        let wmi = wmi::WMIConnection::with_namespace_path("ROOT\\WMI", com).ok()?;
        Some(BrightnessCtl { wmi })
    }
    fn get(&mut self) -> Option<i32> {
        let rows: Vec<BriRow> = self.wmi.query().ok()?;
        rows.first().map(|r| r.current_brightness as i32)
    }
    fn set(&mut self, v: i32) {
        let methods: Vec<BriMethods> = self.wmi.query().unwrap_or_default();
        for m in methods {
            let _ = self.wmi.exec_instance_method::<BriMethods, _, NoOut>(
                &m.path,
                "WmiSetBrightness",
                BriSetIn { timeout: 1, brightness: v.clamp(0, 100) as u8 },
            );
        }
    }
}

// ---------------------------------------------------------------- verse of the day (any JSON API, set verse.api_url; {lang} is replaced by en or ml)
pub fn set_verse_lang(lang: &str) {
    {
        let mut v = st().verse.lock().unwrap();
        v.lang = lang.to_string();
        v.version += 1;
    }
    cfg::set("verse.language", json!(lang));
}

fn verse_worker() {
    let cache = cfg::file("verse_cache.json");
    if let Ok(t) = std::fs::read_to_string(&cache) {
        if let Ok(v) = serde_json::from_str::<Value>(&t) {
            let mut s = st().verse.lock().unwrap();
            for lang in ["en", "ml"] {
                if let Some(text) = v[lang]["text"].as_str() {
                    s.data.insert(lang.into(), (text.to_string(), v[lang]["reference"].as_str().unwrap_or("").to_string()));
                }
            }
            s.version += 1;
        }
    }
    let every = cfg::f("verse.refresh_seconds", 3600.0);
    loop {
        let mut delay = every;
        let mut fresh = HashMap::new();
        let mut err = None;
        for lang in ["en", "ml"] {
            match get_json(&cfg::s("verse.api_url", "").replace("{lang}", lang)) {
                Ok(d) => {
                    if let Some(text) = d["text"].as_str().filter(|t| !t.is_empty()) {
                        fresh.insert(lang.to_string(), (text.to_string(), d["reference"].as_str().unwrap_or("").to_string(), d.clone()));
                    }
                }
                Err(e) => {
                    err = Some(e);
                    break;
                }
            }
        }
        {
            let mut s = st().verse.lock().unwrap();
            if !fresh.is_empty() {
                let mut cache_json = serde_json::Map::new();
                for (lang, (t, r, raw)) in &fresh {
                    s.data.insert(lang.clone(), (t.clone(), r.clone()));
                    cache_json.insert(lang.clone(), raw.clone());
                }
                for (lang, (t, r)) in s.data.iter() {
                    cache_json.entry(lang.clone()).or_insert(json!({"text": t, "reference": r}));
                }
                let _ = std::fs::write(&cache, serde_json::to_string(&Value::Object(cache_json)).unwrap_or_default());
            }
            if err.is_some() {
                delay = 300.0;
            }
            s.error = err;
            s.version += 1;
        }
        sleep(delay);
    }
}

// ---------------------------------------------------------------- servers + sites
fn cert_days(host: &str) -> Option<i64> {
    use std::net::ToSocketAddrs;
    let addr = (host, 443).to_socket_addrs().ok()?.next()?;
    let tcp = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(5)).ok()?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
    let conn = native_tls::TlsConnector::new().ok()?;
    let tls = conn.connect(host, tcp).ok()?;
    let der = tls.peer_certificate().ok()??.to_der().ok()?;
    let (_, cert) = x509_parser::parse_x509_certificate(&der).ok()?;
    let end = cert.validity().not_after.timestamp();
    Some((end - now_f() as i64).div_euclid(86400))
}

fn check_one(item: &Value) -> CheckResult {
    use std::net::ToSocketAddrs;
    let t0 = std::time::Instant::now();
    let ms = || t0.elapsed().as_millis() as i64;
    if item["type"].as_str() == Some("tcp") {
        let host = item["host"].as_str().unwrap_or("");
        let port = item["port"].as_u64().unwrap_or(22) as u16;
        let ok = (host, port)
            .to_socket_addrs()
            .ok()
            .and_then(|mut a| a.next())
            .map(|addr| std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(4)).is_ok())
            .unwrap_or(false);
        return CheckResult { up: ok, ms: if ok { Some(ms()) } else { None }, cert: None };
    }
    let url = item["url"].as_str().unwrap_or("");
    let code = match ureq::get(url).set("User-Agent", "desktop-clock-widget").timeout(Duration::from_secs(8)).call() {
        Ok(r) => r.status(),
        Err(ureq::Error::Status(c, _)) => c,
        Err(_) => return CheckResult { up: false, ms: None, cert: None },
    };
    let mut res = CheckResult { up: code < 500, ms: Some(ms()), cert: None };
    if let Some(rest) = url.strip_prefix("https://") {
        let host = rest.split(['/', ':']).next().unwrap_or("");
        res.cert = cert_days(host);
    }
    res
}

fn servers_worker() {
    let every = cfg::f("servers.refresh_seconds", 60.0);
    loop {
        let checks = cfg::arr("servers.checks");
        let results: Vec<CheckResult> = std::thread::scope(|sc| {
            let hs: Vec<_> = checks.iter().map(|c| sc.spawn(move || check_one(c))).collect();
            hs.into_iter().map(|h| h.join().unwrap_or_default()).collect()
        });
        {
            let mut s = st().servers.lock().unwrap();
            s.results = checks.iter().zip(results).map(|(c, r)| (c["name"].as_str().unwrap_or("").to_string(), r)).collect();
            s.updated = now_f();
            s.version += 1;
        }
        sleep(every);
    }
}

// ---------------------------------------------------------------- bots on the server (read-only ssh)
fn bots_command() -> String {
    let mut parts = vec!["now=$(date +%s)".to_string()];
    for it in cfg::arr("bots.items") {
        let svc = it["service"].as_str().unwrap_or("");
        if svc.is_empty() || !svc.chars().all(|c| c.is_ascii_alphanumeric() || "_.@-".contains(c)) {
            continue; // service names only: never anything shell-like
        }
        parts.push(format!(
            "echo \"{svc} $(systemctl is-active {svc}) $(date -d \"$(systemctl show -p ActiveEnterTimestamp --value {svc})\" +%s 2>/dev/null || echo 0) $now\""
        ));
    }
    parts.join("; ")
}

fn bots_worker() {
    let cmd = bots_command();
    let host = cfg::s("bots.ssh_host", "");
    let every = cfg::f("bots.refresh_seconds", 60.0);
    loop {
        let mut delay = every;
        let out = std::process::Command::new(r"C:\Windows\System32\OpenSSH\ssh.exe")
            .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", &host, &cmd])
            .creation_flags(NO_WINDOW)
            .output();
        let mut b = st().bots.lock().unwrap();
        match out {
            Ok(o) if o.status.success() => {
                let mut rows = HashMap::new();
                for line in String::from_utf8_lossy(&o.stdout).lines() {
                    let bits: Vec<&str> = line.split_whitespace().collect();
                    if bits.len() == 4 {
                        let since: i64 = bits[2].parse().unwrap_or(0);
                        let now: i64 = bits[3].parse().unwrap_or(0);
                        let up_s = if bits[1] == "active" && since > 0 { Some((now - since).max(0)) } else { None };
                        rows.insert(bits[0].to_string(), BotRow { state: bits[1].to_string(), up_s });
                    }
                }
                b.rows = rows;
                b.error = None;
                b.updated = now_f();
            }
            Ok(o) => {
                let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
                b.error = Some(if e.is_empty() { "ssh failed".into() } else { e });
                delay = 30.0;
            }
            Err(e) => {
                b.error = Some(e.to_string());
                delay = 30.0;
            }
        }
        b.version += 1;
        drop(b);
        sleep(delay);
    }
}

// ---------------------------------------------------------------- disks
fn disk_rows(max: usize) -> Vec<(String, u64, u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW};
    let mut rows = Vec::new();
    unsafe {
        let mut buf = [0u16; 512];
        let n = GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) as usize;
        for root in buf[..n.min(buf.len())].split(|c| *c == 0).filter(|r| !r.is_empty()) {
            let mut r = root.to_vec();
            r.push(0);
            let kind = GetDriveTypeW(r.as_ptr());
            if !(kind == 2 || kind == 3 || kind == 4) {
                continue; // removable, fixed, network (not optical / ram disks)
            }
            let mut fsname = [0u16; 32];
            let ok = GetVolumeInformationW(r.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), fsname.as_mut_ptr(), 32);
            if ok == 0 || fsname[0] == 0 {
                continue; // empty card-reader slots
            }
            let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
            if GetDiskFreeSpaceExW(r.as_ptr(), &mut avail, &mut total, &mut free) == 0 {
                continue;
            }
            let name = String::from_utf16_lossy(root).trim_end_matches('\\').to_string();
            rows.push((name, total, total.saturating_sub(free), free));
        }
    }
    rows.sort();
    rows.truncate(max);
    rows
}

fn disks_worker() {
    let every = cfg::f("disks.refresh_seconds", 30.0);
    let max = cfg::i("disks.max_drives", 4) as usize;
    loop {
        let rows = disk_rows(max);
        {
            let mut d = st().disks.lock().unwrap();
            d.rows = rows;
            d.version += 1;
        }
        sleep(every);
    }
}

// ---------------------------------------------------------------- network speed
fn net_bytes() -> Option<(u64, u64)> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t) != 0 || t.is_null() {
            return None;
        }
        let n = (*t).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), n);
        let (mut rx, mut tx) = (0u64, 0u64);
        for r in rows {
            if r.Type == 24 || r.OperStatus != 1 {
                continue; // loopback / not up
            }
            rx += r.InOctets;
            tx += r.OutOctets;
        }
        FreeMibTable(t as *const _);
        Some((rx, tx))
    }
}

fn net_worker() {
    let keep = 60;
    let mut prev = net_bytes();
    let mut prev_t = std::time::Instant::now();
    loop {
        sleep(1.0);
        let cur = net_bytes();
        let now = std::time::Instant::now();
        if let (Some(p), Some(c)) = (prev, cur) {
            let dt = now.duration_since(prev_t).as_secs_f64().max(0.001);
            let mut n = st().net.lock().unwrap();
            n.down.push(c.0.saturating_sub(p.0) as f64 / dt);
            n.up.push(c.1.saturating_sub(p.1) as f64 / dt);
            let l = n.down.len();
            if l > keep {
                n.down.drain(..l - keep);
                n.up.drain(..l - keep);
            }
            n.version += 1;
        }
        prev = cur;
        prev_t = now;
    }
}
