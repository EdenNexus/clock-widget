//! Every card of the dashboard: what it draws and how it reacts to the mouse. A card is a pure
//! function of the shared data (core.rs) and the clock, drawn fresh each frame (immediate mode),
//! so there is no "redraw when changed" bookkeeping.
use crate::config as cfg;
use crate::core::*;
use crate::gfx::*;
use chrono::{Datelike, Timelike};
use std::collections::HashMap;
use std::sync::OnceLock;

pub struct Theme {
    pub text: Rgba,
    pub sub: Rgba,
    pub line: Rgba,
    pub dark: Rgba,
    pub sec: Rgba,
    pub good: Rgba,
    pub low: Rgba,
    pub sun: Rgba,
    pub cloud: Rgba,
    pub rain: Rgba,
    pub snow: Rgba,
}

pub fn th() -> &'static Theme {
    static T: OnceLock<Theme> = OnceLock::new();
    T.get_or_init(|| Theme {
        text: cfg::color("theme.text", "#ffffff"),
        sub: cfg::color("theme.sub", "#c6d2de"),
        line: cfg::color("theme.line", "#8fa0b2"),
        dark: cfg::color("theme.dark", "#1b2733"),
        sec: cfg::color("theme.second_hand", "#ffffff"),
        good: cfg::color("theme.good", "#7ee787"),
        low: cfg::color("theme.bad", "#ff6b6b"),
        sun: cfg::color("theme.sun", "#ffcf5a"),
        cloud: cfg::color("theme.cloud", "#f4f7fb"),
        rain: cfg::color("theme.rain", "#7cc4ff"),
        snow: cfg::color("theme.snow", "#ffffff"),
    })
}

const RING: Rgba = [0xe8, 0xee, 0xf4, 255];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CardKind {
    Clock,
    Calendar,
    Weather,
    Process,
    Music,
    Battery,
    Wifi,
    Clipboard,
    ScreenTime,
    Devices,
    Crypto,
    Control,
    Verse,
    Quick,
    Servers,
    Sites,
    Disks,
    Sun,
    Net,
    Bots,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Media(&'static str),
    ClipClear,
    ClipDel(usize),
    ClipCopy(usize),
    Lang(&'static str),
    Launch(usize),
    Mute,
    Slider(usize), // 0 = volume, 1 = brightness
}

pub struct Card {
    pub kind: CardKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub top_cut: f32,
    // clock
    label: String,
    tz: Option<chrono_tz::Tz>,
    size: f32,
    wide: bool,
    sec_disp: f32,
    sec_from: f32,
    sec_to: f32,
    sec_t0: f64,
    turns: i32,
    last_sec: i32,
    have_sec: bool,
    // clipboard
    clip_items: Vec<String>,
    clip_last: Option<String>,
    clip_flash: f64,
    clip_copied: Option<(usize, f64)>,
    // controls
    ctl_seen: u64,
    disp: [Option<f32>; 2],
    disp_from: [f32; 2],
    disp_to: [f32; 2],
    disp_t0: [f64; 2],
    pub active: Option<usize>,
    // quick launch
    hov: Option<usize>,
    ring_from: Vec<f32>,
    ring_to: Vec<f32>,
    ring_t0: Vec<f64>,
    flash: Option<(usize, f64, bool)>,
    // redraw bookkeeping
    pub dirty: bool,
    pub last_draw: f64,
    pub fast: std::rc::Rc<std::cell::Cell<f64>>,
}

pub fn short(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

fn hm(sec: i64) -> String {
    if sec >= 3600 {
        format!("{}h {:02}m", sec / 3600, sec % 3600 / 60)
    } else {
        format!("{}m", sec / 60)
    }
}

fn age(sec: i64) -> String {
    if sec >= 86400 {
        format!("{}d {}h", sec / 86400, sec % 86400 / 3600)
    } else if sec >= 3600 {
        format!("{}h {:02}m", sec / 3600, sec % 3600 / 60)
    } else {
        format!("{}m", (sec / 60).max(1))
    }
}

fn rate(b: f64) -> String {
    if b >= 1048576.0 {
        format!("{:.1} MB/s", b / 1048576.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB/s", b / 1024.0)
    } else {
        format!("{:.0} B/s", b)
    }
}

fn clock12(h: u32, m: u32) -> String {
    let (h12, ap) = (if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" });
    format!("{h12}:{m:02} {ap}")
}

fn local_clock12(ts: f64) -> String {
    use chrono::TimeZone;
    let d = chrono::Local.timestamp_opt(ts as i64, 0).single().unwrap_or_else(chrono::Local::now);
    clock12(d.hour(), d.minute())
}

use Anchor::{Center as C, E, W};

impl Card {
    pub fn new(kind: CardKind, x: f32, y: f32, w: f32, h: f32, top_cut: f32) -> Card {
        Card {
            kind, x, y, w, h, top_cut,
            label: String::new(), tz: None, size: 0.0, wide: false,
            sec_disp: 0.0, sec_from: 0.0, sec_to: 0.0, sec_t0: 0.0, turns: 0, last_sec: 0, have_sec: false,
            clip_items: vec![], clip_last: None, clip_flash: -10.0, clip_copied: None,
            ctl_seen: u64::MAX, disp: [None; 2], disp_from: [0.0; 2], disp_to: [0.0; 2], disp_t0: [0.0; 2], active: None,
            hov: None, ring_from: vec![], ring_to: vec![], ring_t0: vec![], flash: None,
            dirty: true, last_draw: 0.0, fast: Default::default(),
        }
    }

    pub fn clock(label: &str, tz: Option<chrono_tz::Tz>, size: f32, x: f32, y: f32, w: Option<f32>) -> Card {
        let mut c = Card::new(CardKind::Clock, x, y, w.unwrap_or(size), size, 0.0);
        c.label = label.to_string();
        c.tz = tz;
        c.size = size;
        c.wide = w.map(|w| w >= size * 1.5).unwrap_or(false);
        c
    }

    fn hh(&self) -> f32 {
        self.h + self.top_cut
    }

    fn rule(&self, cv: &mut Canvas, y: f32) {
        cv.line(20.0, y, self.w - 20.0, y, th().line, 1.0, false);
    }

    /// Does this card need repainting now? Static cards refresh once a second; animated ones more often.
    pub fn due(&self, now: f64) -> bool {
        if self.dirty || self.last_draw == 0.0 {
            return true;
        }
        let age = now - self.last_draw;
        if now < self.fast.get() {
            return age >= 0.03;
        }
        match self.kind {
            CardKind::Clock => {
                if cfg::b("look.smooth_seconds", false) { age >= 0.033 } else { (now as i64) != (self.last_draw as i64) }
            }
            CardKind::Weather | CardKind::Servers | CardKind::Sites | CardKind::Bots => age >= 0.1,
            CardKind::Music => {
                let playing = st().media.lock().unwrap().data.as_ref().map(|d| d.status == "Playing").unwrap_or(false);
                age >= if playing { 0.083 } else { 0.5 }
            }
            CardKind::Battery => {
                let charging = st().sys.lock().unwrap().battery.as_ref().map(|b| b.plugged && b.pct < 99.0).unwrap_or(false);
                age >= if charging { 0.1 } else { 1.0 }
            }
            CardKind::Control | CardKind::Clipboard => age >= 0.25,
            CardKind::Quick => age >= 0.5,
            _ => age >= 1.0,
        }
    }

    pub fn draw(&mut self, cv: &mut Canvas, now: f64) {
        self.dirty = false;
        self.last_draw = now;
        cv.ydelta = -self.top_cut;
        match self.kind {
            CardKind::Clock => self.draw_clock(cv, now),
            CardKind::Calendar => self.draw_calendar(cv),
            CardKind::Weather => self.draw_weather(cv, now),
            CardKind::Process => self.draw_process(cv),
            CardKind::Music => self.draw_music(cv, now),
            CardKind::Battery => self.draw_battery(cv, now),
            CardKind::Wifi => self.draw_wifi(cv),
            CardKind::Clipboard => self.draw_clipboard(cv, now),
            CardKind::ScreenTime => self.draw_screen(cv),
            CardKind::Devices => self.draw_devices(cv),
            CardKind::Crypto => self.draw_crypto(cv),
            CardKind::Control => self.draw_control(cv, now),
            CardKind::Verse => self.draw_verse(cv),
            CardKind::Quick => self.draw_quick(cv, now),
            CardKind::Servers | CardKind::Sites => self.draw_status(cv, now),
            CardKind::Disks => self.draw_disks(cv),
            CardKind::Sun => self.draw_sun(cv),
            CardKind::Net => self.draw_net(cv),
            CardKind::Bots => self.draw_bots(cv, now),
        }
    }

    // ------------------------------------------------------------ clock
    fn pt(&self, cx: f32, cy: f32, angle: f32, radius: f32) -> (f32, f32) {
        let a = (angle - 90.0).to_radians();
        (cx + radius * a.cos(), cy + radius * a.sin())
    }

    fn draw_clock(&mut self, cv: &mut Canvas, now: f64) {
        let t = th();
        let smooth = cfg::b("look.smooth_seconds", false);
        let size = self.size;
        let k = size / 240.0;
        let (cx, cy) = (size / 2.0, size / 2.0);
        let r = size / 2.0 - if self.wide { 6.0 } else { 8.0 };
        let big = size >= 200.0;
        // the time in this clock's zone
        let ndt = match self.tz {
            Some(z) => chrono::Utc::now().with_timezone(&z).naive_local(),
            None => chrono::Local::now().naive_local(),
        };
        let frac = (now % 1.0) as f32;
        cv.oval(cx - r, cy - r, cx + r, cy + r, None, Some((RING, (2.0 * k).round().max(1.0))));
        for i in 0..60 {
            let (major, quarter) = (i % 5 == 0, i % 15 == 0);
            if !major && !big {
                continue;
            }
            let inner = r - if quarter { 14.0 * k } else if major { 9.0 * k } else { 5.0 * k };
            let (x1, y1) = self.pt(cx, cy, i as f32 * 6.0, inner);
            let (x2, y2) = self.pt(cx, cy, i as f32 * 6.0, r - 3.0 * k);
            let w = ((if quarter { 3.0 } else if major { 2.0 } else { 1.0 }) * k).round().max(1.0);
            cv.line(x1, y1, x2, y2, if major { t.text } else { t.line }, w, true);
        }
        if big {
            for n in 1..=12 {
                let (x, y) = self.pt(cx, cy, n as f32 * 30.0, r - 30.0 * k);
                cv.text(x, y, &n.to_string(), light(15.0), t.text, C);
            }
        }
        let digital = clock12(ndt.hour(), ndt.minute());
        if self.wide {
            let tx = size + (self.w - size) / 2.0;
            cv.text(tx, cy - 22.0, &self.label, semi(9.0), t.sub, C);
            cv.text(tx, cy + 1.0, &digital, semi(17.0), t.text, C);
        } else if !self.label.is_empty() {
            cv.text(cx, cy + size * 0.20, &self.label, semi(7.0), t.sub, C);
            cv.text(cx, cy + size * 0.30, &digital, semi(9.0), t.text, C);
        } else {
            cv.text(cx, cy - 34.0, &digital, semi(15.0), t.text, C);
            let date = ndt.format("%a %d %b").to_string().to_uppercase();
            cv.text(cx, cy + 36.0, &date, base(9.0), t.sub, C);
        }
        // hands
        let sec_i = ndt.second() as i32;
        let sec = sec_i as f32 + if smooth { frac } else { 0.0 };
        let minute = ndt.minute() as f32 + sec / 60.0;
        let hour = (ndt.hour() % 12) as f32 + minute / 60.0;
        let target = sec * 6.0;
        if smooth {
            self.sec_disp = target;
        } else {
            if !self.have_sec {
                self.have_sec = true;
                self.last_sec = sec_i;
                self.sec_disp = target;
                self.sec_from = target;
                self.sec_to = target;
            } else if sec_i != self.last_sec {
                if sec_i < self.last_sec {
                    self.turns += 1; // went past 59 -> 0: keep the angle increasing
                }
                self.last_sec = sec_i;
                self.sec_from = self.sec_disp;
                self.sec_to = target + 360.0 * self.turns as f32;
                self.sec_t0 = now;
            }
            let p = (((now - self.sec_t0) / 0.2) as f32).clamp(0.0, 1.0);
            self.sec_disp = lerp(self.sec_from, self.sec_to, ease_out(p));
            if p < 1.0 {
                cv.fast(0.1);
            }
        }
        let hand = |cv: &mut Canvas, me: &Card, angle: f32, len: f32, tail: f32, col: Rgba, w: f32| {
            let (x2, y2) = me.pt(cx, cy, angle, len);
            let (x1, y1) = me.pt(cx, cy, angle + 180.0, tail);
            cv.line(x1, y1, x2, y2, col, w, true);
        };
        hand(cv, self, hour * 30.0, r * 0.50, 0.0, t.text, (6.0 * k).round().max(3.0));
        hand(cv, self, minute * 6.0, r * 0.74, 0.0, t.text, (4.0 * k).round().max(2.0));
        hand(cv, self, self.sec_disp, r * 0.84, 18.0 * k, t.sec, (2.0 * k).round().max(1.0));
        let d = 5.0 * k + 1.0;
        cv.oval(cx - d, cy - d, cx + d, cy + d, Some(t.sec), None);
    }

    // ------------------------------------------------------------ calendar
    fn draw_calendar(&mut self, cv: &mut Canvas) {
        let t = th();
        let today = chrono::Local::now().date_naive();
        let first_weekday: i64 = if cfg::s("calendar.week_starts_on", "sunday").to_lowercase().starts_with("sun") { 6 } else { 0 };
        cv.text(20.0, 28.0, &today.format("%B %Y").to_string(), semi(14.0), t.text, W);
        let col_w = (self.w - 28.0) / 7.0;
        let names = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
        for i in 0..7 {
            let n = names[((first_weekday + i) % 7) as usize];
            cv.text(14.0 + col_w * (i as f32 + 0.5), 64.0, n, semi(8.0), t.sub, C);
        }
        self.rule(cv, 78.0);
        let first = today.with_day(1).unwrap();
        let offset = (first.weekday().num_days_from_monday() as i64 - first_weekday).rem_euclid(7);
        let days = {
            let (y, m) = (today.year(), today.month());
            let next = if m == 12 { chrono::NaiveDate::from_ymd_opt(y + 1, 1, 1) } else { chrono::NaiveDate::from_ymd_opt(y, m + 1, 1) };
            (next.unwrap() - first).num_days()
        };
        let weeks = ((offset + days + 6) / 7) as usize;
        let step = (40.0f32).min((self.h - 34.0 - 104.0) / ((weeks as f32) - 1.0).max(1.0));
        for row in 0..weeks {
            let y = 104.0 + row as f32 * step;
            for i in 0..7 {
                let d = row as i64 * 7 + i - offset + 1;
                if d < 1 || d > days {
                    continue;
                }
                let x = 14.0 + col_w * (i as f32 + 0.5);
                if d == today.day() as i64 {
                    cv.oval(x - 14.0, y - 14.0, x + 14.0, y + 14.0, Some(t.text), None);
                    cv.text(x, y, &d.to_string(), bold(11.0), t.dark, C);
                } else {
                    cv.text(x, y, &d.to_string(), base(11.0), t.text, C);
                }
            }
        }
    }

    // ------------------------------------------------------------ weather
    fn draw_weather(&mut self, cv: &mut Canvas, now: f64) {
        let t = th();
        let (data, error) = {
            let w = st().weather.lock().unwrap();
            (w.data.clone(), w.error.clone())
        };
        let Some(d) = data else {
            let msg = if error.is_some() { cfg::t("WeatherCard.weather_unavailable") } else { cfg::t("WeatherCard.getting_weather") };
            cv.text(self.w / 2.0, self.h / 2.0, &msg, semi(11.0), t.text, C);
            return;
        };
        let w = self.w;
        cv.text(20.0, 28.0, &d.city, semi(14.0), t.text, W);
        cv.text(20.0, 50.0, wmo(d.code), base(10.0), t.sub, W);
        draw_weather_icon(cv, w - 50.0, 50.0, 56.0, d.code, now);
        cv.text(16.0, 108.0, &format!("{:.0}\u{b0}", d.temp), light(54.0), t.text, W);
        cv.text(w - 20.0, 96.0, &cfg::fmt(&cfg::t("WeatherCard.h_0_0f"), &[format!("{:.0}", d.hi)]), semi(10.0), t.text, E);
        cv.text(w - 20.0, 116.0, &cfg::fmt(&cfg::t("WeatherCard.l_0_0f"), &[format!("{:.0}", d.lo)]), semi(10.0), t.sub, E);
        let upd = local_clock12(d.fetched);
        let stale = if error.is_some() { cfg::t("WeatherCard.offline") } else { String::new() };
        cv.text(20.0, 156.0, &cfg::fmt(&cfg::t("WeatherCard.feels_0_0f_humidity"), &[format!("{:.0}", d.feels), format!("{:.0}", d.humidity)]), base(9.0), t.sub, W);
        cv.text(20.0, 174.0, &cfg::fmt(&cfg::t("WeatherCard.wind_0_0f_km"), &[format!("{:.0}", d.wind), upd, stale]), base(9.0), t.sub, W);
        self.rule(cv, 194.0);
        if !d.hourly.is_empty() {
            cv.text(20.0, 210.0, &cfg::t("WeatherCard.today_by_hour"), semi(8.0), t.sub, W);
            self.graph(cv, &d.hourly, d.now, now);
        }
    }

    fn graph(&self, cv: &mut Canvas, temps: &[f64], now_h: f64, now: f64) {
        let t = th();
        let (gx0, gx1, gy0, gy1) = (24.0f32, self.w - 24.0, 238.0f32, self.h - 28.0);
        let n = temps.len();
        if n < 2 {
            return;
        }
        let lo = temps.iter().cloned().fold(f64::MAX, f64::min);
        let hi = temps.iter().cloned().fold(f64::MIN, f64::max);
        let span = if hi - lo == 0.0 { 1.0 } else { hi - lo };
        let xy = |i: f64, tv: f64| -> (f32, f32) {
            (gx0 + (gx1 - gx0) * i as f32 / (n - 1) as f32, gy1 - ((tv - lo) / span) as f32 * (gy1 - gy0))
        };
        let pts: Vec<(f32, f32)> = temps.iter().enumerate().map(|(i, v)| xy(i as f64, *v)).collect();
        let mut poly = vec![(gx0, gy1)];
        poly.extend(pts.iter().cloned());
        poly.push((gx1, gy1));
        cv.polygon(&poly, [255, 255, 255, 34]);
        cv.polyline(&pts, t.text, 2.0, true);
        for (h, lab) in [(0usize, "12A"), (6, "6A"), (12, "12P"), (18, "6P"), (23, "11P")] {
            let (x, _) = xy(h.min(n - 1) as f64, lo);
            cv.text(x, gy1 + 13.0, lab, base(7.0), t.sub, C);
        }
        let imax = temps.iter().position(|v| *v == hi).unwrap_or(0);
        let imin = temps.iter().position(|v| *v == lo).unwrap_or(0);
        let (x, y) = xy(imax as f64, hi);
        cv.text(x, y - 9.0, &format!("{:.0}\u{b0}", hi), semi(8.0), t.text, C);
        let (x, y) = xy(imin as f64, lo);
        cv.text(x, y - 9.0, &format!("{:.0}\u{b0}", lo), semi(8.0), t.sub, C);
        let i0 = (now_h as i64).clamp(0, n as i64 - 2) as usize;
        let f = (now_h - i0 as f64).clamp(0.0, 1.0);
        let (nx, ny) = xy(i0 as f64 + f, temps[i0] + (temps[i0 + 1] - temps[i0]) * f);
        let mut y = gy0 - 6.0; // dashed "now" line
        while y < gy1 {
            cv.line(nx, y, nx, (y + 2.0).min(gy1), t.line, 1.0, false);
            y += 5.0;
        }
        let r = 5.0 + 1.6 * (0.5 + 0.5 * (now * 3.0).sin() as f32);
        cv.oval(nx - r, ny - r, nx + r, ny + r, Some(t.text), Some((t.sun, 2.0)));
    }

    // ------------------------------------------------------------ top processes
    fn draw_process(&mut self, cv: &mut Canvas) {
        let t = th();
        let p = st().procs.lock().unwrap().clone();
        let w = self.w;
        let narrow = w < 400.0;
        cv.text(20.0, 22.0, &cfg::t("ProcessCard.top_processes"), semi(8.0), t.sub, W);
        let totals = format!("CPU {:.0}%   \u{b7}   RAM {:.0}%", p.cpu, p.ram);
        if narrow {
            cv.text(20.0, 44.0, &totals, semi(9.0), t.text, W);
            self.rule(cv, 58.0);
        } else {
            cv.text(w - 22.0, 22.0, &totals, semi(9.0), t.text, E);
            self.rule(cv, 40.0);
        }
        let scale = p.rows.iter().map(|r| r.1).fold(10.0f64, f64::max);
        let mb = |b: u64| format!("{} MB", group_thousands((b as f64 / 1048576.0).round() as u64));
        if narrow {
            let fit = (((self.hh() - 104.0) / 34.0).floor() as usize + 1).max(1);
            for (i, (name, cpu, rss, n)) in p.rows.iter().take(fit).enumerate() {
                let y = 78.0 + i as f32 * 34.0;
                let label = if *n == 1 { name.clone() } else { format!("{name} \u{d7}{n}") };
                cv.text(20.0, y, &short(&label.chars().take(13).collect::<String>(), 13), base(10.0), t.text, W);
                cv.text(w - 20.0, y, &format!("{:.1}%  \u{b7}  {}", cpu, mb(*rss)), base(9.0), t.sub, E);
                cv.line(20.0, y + 15.0, w - 20.0, y + 15.0, t.line, 3.0, true);
                let frac = (cpu / scale).min(1.0) as f32;
                cv.line(20.0, y + 15.0, 20.0 + ((w - 40.0) * frac).max(0.01), y + 15.0, if *cpu < 50.0 { t.text } else { t.sun }, 3.0, true);
            }
            return;
        }
        let (bx0, bx1) = (w * 0.42, w * 0.66);
        let fit = (((self.hh() - 76.0) / 25.0).floor() as usize + 1).max(1);
        for (i, (name, cpu, rss, n)) in p.rows.iter().take(fit).enumerate() {
            let y = 62.0 + i as f32 * 25.0;
            let label = if *n == 1 { name.clone() } else { format!("{name}  \u{d7}{n}") };
            cv.text(22.0, y, &label.chars().take(26).collect::<String>(), base(10.0), t.text, W);
            cv.line(bx0, y, bx1, y, t.line, 4.0, true);
            let fill = bx0 + (bx1 - bx0) * (cpu / scale).min(1.0) as f32;
            if fill > bx0 {
                cv.line(bx0, y, fill, y, if *cpu < 50.0 { t.text } else { t.sun }, 4.0, true);
            }
            cv.text(w * 0.80, y, &format!("{:.1}%", cpu), semi(10.0), t.text, E);
            cv.text(w - 22.0, y, &mb(*rss), base(10.0), t.sub, E);
        }
    }

    // ------------------------------------------------------------ now playing
    fn music_buttons(&self) -> Vec<(f32, f32, f32, f32, &'static str)> {
        let (cx, y) = (self.w / 2.0, self.hh() - 38.0);
        vec![
            (cx - 62.0 - 20.0, y - 20.0, cx - 62.0 + 20.0, y + 20.0, "prev"),
            (cx - 24.0, y - 24.0, cx + 24.0, y + 24.0, "toggle"),
            (cx + 62.0 - 20.0, y - 20.0, cx + 62.0 + 20.0, y + 20.0, "next"),
        ]
    }

    fn draw_music(&mut self, cv: &mut Canvas, now: f64) {
        let t = th();
        let d = st().media.lock().unwrap().data.clone();
        cv.text(20.0, 22.0, &cfg::t("MusicCard.now_playing"), semi(8.0), t.sub, W);
        let active = d.is_some();
        let playing = d.as_ref().map(|d| d.status == "Playing").unwrap_or(false);
        if let Some(d) = &d {
            let app = d.app.split('!').next().unwrap_or("").replace(".exe", "");
            let title = if d.title.is_empty() { cfg::t("MusicCard.unknown") } else { d.title.clone() };
            cv.text(20.0, 58.0, &short(&title, 24), semi(13.0), t.text, W);
            cv.text(20.0, 80.0, &short(if d.artist.is_empty() { &app } else { &d.artist }, 30), base(10.0), t.sub, W);
            if !app.is_empty() {
                cv.text(self.w - 20.0, 22.0, &short(&app, 16), base(8.0), t.sub, E);
            }
        } else {
            cv.text(20.0, 58.0, &cfg::t("MusicCard.nothing_playing"), semi(13.0), t.sub, W);
            cv.text(20.0, 80.0, &cfg::t("MusicCard.start_music_or_a"), base(10.0), t.sub, W);
        }
        let (cx, y) = (self.w / 2.0, self.hh() - 38.0);
        let dim = if active { t.text } else { t.line };
        let px = cx - 62.0;
        cv.rect(px - 9.0, y - 8.0, px - 7.0, y + 8.0, Some(dim), None);
        cv.polygon(&[(px + 9.0, y - 8.0), (px + 9.0, y + 8.0), (px - 5.0, y)], dim);
        cv.oval(cx - 21.0, y - 21.0, cx + 21.0, y + 21.0, Some(dim), None);
        if playing {
            cv.rect(cx - 7.0, y - 8.0, cx - 2.0, y + 8.0, Some(t.dark), None);
            cv.rect(cx + 2.0, y - 8.0, cx + 7.0, y + 8.0, Some(t.dark), None);
        } else {
            cv.polygon(&[(cx - 5.0, y - 9.0), (cx - 5.0, y + 9.0), (cx + 9.0, y)], t.dark);
        }
        let nx = cx + 62.0;
        cv.polygon(&[(nx - 9.0, y - 8.0), (nx - 9.0, y + 8.0), (nx + 5.0, y)], dim);
        cv.rect(nx + 7.0, y - 8.0, nx + 9.0, y + 8.0, Some(dim), None);
        if playing {
            for i in 0..4 {
                let h = 3.0 + 11.0 * (0.5 + 0.5 * (now * (6.0 + i as f64 * 1.7) + i as f64 * 1.3).sin() as f32);
                let x = 112.0 + i as f32 * 6.0;
                cv.rect(x, 27.0 - h, x + 3.5, 27.0, Some(t.good), None);
            }
        }
    }

    // ------------------------------------------------------------ battery + Wi-Fi
    fn draw_battery(&mut self, cv: &mut Canvas, now: f64) {
        let t = th();
        let b = st().sys.lock().unwrap().battery.clone();
        let cy = 44.0;
        cv.text(20.0, 14.0, &cfg::t("BatteryCard.battery"), semi(8.0), t.sub, W);
        let Some(b) = b else {
            cv.text(20.0, cy, &cfg::t("BatteryCard.no_battery"), semi(11.0), t.sub, W);
            return;
        };
        let pct = b.pct.clamp(0.0, 100.0) as f32;
        let colour = if pct <= 15.0 && !b.plugged { t.low } else if pct <= 30.0 && !b.plugged { t.sun } else { t.good };
        let (x0, y0) = (20.0, cy - 9.0);
        cv.rect(x0, y0, x0 + 40.0, y0 + 18.0, None, Some((RING, 2.0)));
        cv.rect(x0 + 40.0, y0 + 5.0, x0 + 43.0, y0 + 13.0, Some(RING), None);
        let fill = if b.plugged && pct < 99.0 {
            lerp_color(colour, [255, 255, 255, 255], 0.45 * (0.5 + 0.5 * (now * 3.0).sin() as f32)) // glows while charging
        } else {
            colour
        };
        cv.rect(x0 + 3.0, y0 + 3.0, x0 + 3.0 + 34.0 * pct / 100.0, y0 + 15.0, Some(fill), None);
        let sub = if b.plugged {
            if pct >= 99.0 { cfg::t("BatteryCard.fully_charged") } else { cfg::t("BatteryCard.charging") }
        } else if b.secs > 0 {
            cfg::fmt(&cfg::t("BatteryCard.0_h_1_m"), &[(b.secs / 3600).to_string(), (b.secs % 3600 / 60).to_string()])
        } else {
            cfg::t("BatteryCard.on_battery")
        };
        cv.text(74.0, cy, &format!("{:.0}%", pct), semi(14.0), t.text, W);
        cv.text(self.w - 16.0, cy, &sub, base(9.0), t.sub, E);
    }

    fn draw_wifi(&mut self, cv: &mut Canvas) {
        let t = th();
        let w = st().sys.lock().unwrap().wifi.clone();
        let cy = 44.0;
        cv.text(20.0, 14.0, &cfg::t("WifiCard.wi_fi"), semi(8.0), t.sub, W);
        let Some(w) = w else {
            cv.text(20.0, cy, &cfg::t("WifiCard.wi_fi_not_connected"), semi(11.0), t.sub, W);
            return;
        };
        let lit = 1 + (w.signal / 25).min(3);
        for i in 0..4 {
            let h = 6.0 + i as f32 * 5.0;
            cv.rect(20.0 + i as f32 * 8.0, cy + 11.0 - h, 26.0 + i as f32 * 8.0, cy + 11.0, Some(if (i as i64) < lit { t.text } else { t.line }), None);
        }
        cv.text(62.0, cy - 8.0, &short(&w.ssid, 22), semi(11.0), t.text, W);
        let line = cfg::fmt(&cfg::t("WifiCard.band_signal"), &[w.band.clone(), w.signal.to_string()]);
        cv.text(62.0, cy + 10.0, line.trim_matches(|c| c == ' ' || c == '\u{b7}'), base(9.0), t.sub, W);
    }

    // ------------------------------------------------------------ clipboard history
    fn clip_rows(&self) -> Vec<(f32, f32, f32, f32, Action)> {
        let mut rows = vec![];
        if self.clip_items.is_empty() {
            return rows;
        }
        rows.push((self.w - 70.0, 8.0, self.w - 8.0, 36.0, Action::ClipClear));
        for i in 0..self.clip_items.len() {
            let y = 62.0 + i as f32 * 29.0;
            rows.push((8.0, y - 14.0, self.w - 42.0, y + 14.0, Action::ClipCopy(i)));
            let bx = self.w - 26.0;
            rows.push((bx - 14.0, y - 14.0, bx + 14.0, y + 14.0, Action::ClipDel(i)));
        }
        rows
    }

    fn draw_clipboard(&mut self, cv: &mut Canvas, now: f64) {
        let t = th();
        let keep = cfg::i("clipboard.keep", 5) as usize;
        let inbox: Vec<String> = std::mem::take(&mut *st().clip_inbox.lock().unwrap());
        for text in inbox {
            if self.clip_last.as_deref() == Some(&text) {
                continue;
            }
            self.clip_last = Some(text.clone());
            let text: String = text.chars().take(5000).collect();
            self.clip_items.retain(|x| *x != text);
            self.clip_items.insert(0, text);
            self.clip_items.truncate(keep);
            self.clip_flash = now;
        }
        cv.text(20.0, 22.0, &cfg::t("ClipboardCard.clipboard"), semi(8.0), t.sub, W);
        if self.clip_items.is_empty() {
            cv.text(20.0, 62.0, &cfg::t("ClipboardCard.nothing_copied_yet"), semi(11.0), t.sub, W);
            return;
        }
        cv.text(self.w - 20.0, 22.0, &cfg::t("ClipboardCard.clear"), semi(8.0), t.sub, E);
        self.rule(cv, 40.0);
        if now - self.clip_flash < 0.95 {
            cv.fast(0.1);
        }
        for (i, text) in self.clip_items.iter().enumerate() {
            let y = 62.0 + i as f32 * 29.0;
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut colour = if i == 0 { t.text } else { t.sub };
            let fresh = ((now - self.clip_flash) / 0.9) as f32;
            if i == 0 && fresh < 1.0 {
                colour = lerp_color(t.sun, t.text, fresh.max(0.0));
            }
            if let Some((ci, ct)) = self.clip_copied {
                if ci == i && now - ct < 0.3 {
                    colour = t.sun;
                    cv.fast(0.1);
                }
            }
            cv.text(20.0, y, &short(&line, 25), base(10.0), colour, W);
            let bx = self.w - 26.0;
            cv.oval(bx - 10.0, y - 10.0, bx + 10.0, y + 10.0, None, Some((t.line, 1.0)));
            cv.line(bx - 4.0, y - 4.0, bx + 4.0, y + 4.0, t.text, 2.0, true);
            cv.line(bx - 4.0, y + 4.0, bx + 4.0, y - 4.0, t.text, 2.0, true);
        }
    }

    // ------------------------------------------------------------ screen time
    fn draw_screen(&mut self, cv: &mut Canvas) {
        let t = th();
        let s = st().screen.lock().unwrap().clone();
        cv.text(20.0, 22.0, &cfg::t("ScreenTimeCard.screen_time_today"), semi(8.0), t.sub, W);
        cv.text(20.0, 62.0, &hm(s.total), light(32.0), t.text, W);
        cv.oval(self.w - 30.0, 56.0, self.w - 20.0, 66.0, Some(if s.active { t.good } else { t.line }), None);
        self.rule(cv, 94.0);
        let mut pairs: Vec<(String, String, i64)> = vec![];
        for (app, ts) in &s.titles {
            for (title, sec) in ts {
                if *sec >= 5 {
                    pairs.push((app.clone(), title.clone(), *sec));
                }
            }
        }
        pairs.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
        let fit = (((self.hh() - 112.0) / 28.0).floor() as i64).max(2) as usize;
        let names = cfg::get("screen_time.app_names");
        for (i, (app, title, sec)) in pairs.iter().take(fit).enumerate() {
            let y = 118.0 + i as f32 * 28.0;
            let name = names[app].as_str().map(|s| s.to_string()).or_else(|| names[app.to_lowercase()].as_str().map(|s| s.to_string())).unwrap_or_else(|| {
                let mut c = app.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            });
            let label = format!("{}{}", name, if title.is_empty() { "" } else { ":" });
            cv.text(20.0, y, &label, semi(10.0), t.text, W);
            if !title.is_empty() {
                let x = 20.0 + cv.text_width(&label, semi(10.0)) + 6.0;
                let room = self.w - 20.0 - 44.0 - x;
                let mut title: Vec<char> = title.chars().collect();
                while !title.is_empty() && cv.text_width(&title.iter().collect::<String>(), base(10.0)) > room {
                    if title.len() > 2 {
                        title.truncate(title.len() - 2);
                        while title.last().map(|c| c.is_whitespace()).unwrap_or(false) {
                            title.pop();
                        }
                        title.push('…');
                        if title.len() >= 2 && title[title.len() - 2] == '…' {
                            title.pop();
                        }
                    } else {
                        title.clear();
                    }
                }
                cv.text(x, y, &title.iter().collect::<String>(), base(10.0), t.sub, W);
            }
            cv.text(self.w - 20.0, y, &hm(*sec), base(10.0), t.sub, E);
        }
        if pairs.is_empty() {
            cv.text(20.0, 122.0, &cfg::t("ScreenTimeCard.programs_and_pages_show"), base(9.0), t.sub, W);
        }
    }

    // ------------------------------------------------------------ Bluetooth + USB
    fn draw_devices(&mut self, cv: &mut Canvas) {
        let t = th();
        let d = st().devices.lock().unwrap().data.clone();
        cv.text(20.0, 22.0, &cfg::t("DevicesCard.bluetooth_usb"), semi(8.0), t.sub, W);
        let mut rows: Vec<(String, String, bool)> = vec![];
        if let Some((bt, usb)) = &d {
            let mut bt = bt.clone();
            bt.sort_by_key(|b| !b.connected);
            for b in bt {
                let status = if b.connected {
                    b.battery.map(|p| format!("{p}%")).unwrap_or_else(|| cfg::t("DevicesCard.connected"))
                } else {
                    cfg::t("DevicesCard.not_connected")
                };
                rows.push((b.name.clone(), status, b.connected));
            }
            for (name, free) in usb {
                rows.push((name.clone(), format!("{:.0} GB free", free / 1073741824.0), true));
            }
        }
        if rows.is_empty() {
            let msg = if d.is_some() { cfg::t("DevicesCard.no_devices_found") } else { cfg::t("DevicesCard.looking_for_devices") };
            cv.text(20.0, 66.0, &msg, semi(11.0), t.sub, W);
            return;
        }
        let ncol = ((self.w / 200.0).floor() as usize).max(1);
        let max_rows = 1;
        let shown = rows.len().min(ncol * max_rows);
        let colw = (self.w - 24.0) / ncol as f32;
        for (i, (name, status, lit)) in rows.iter().take(shown).enumerate() {
            let (row, col) = (i / ncol, i % ncol);
            let (x0, y) = (12.0 + col as f32 * colw, 52.0 + row as f32 * 36.0);
            cv.oval(x0 + 8.0, y - 4.0, x0 + 16.0, y + 4.0, if *lit { Some(t.good) } else { None }, Some((if *lit { t.good } else { t.line }, 1.0)));
            cv.text(x0 + 24.0, y, &short(name, 20), semi(10.0), if *lit { t.text } else { t.sub }, W);
            cv.text(x0 + 24.0, y + 17.0, status, base(9.0), t.sub, W);
        }
        if rows.len() > shown {
            cv.text(self.w - 20.0, 22.0, &cfg::fmt(&cfg::t("DevicesCard.0_more"), &[(rows.len() - shown).to_string()]), base(8.0), t.sub, E);
        }
    }

    // ------------------------------------------------------------ crypto
    fn draw_crypto(&mut self, cv: &mut Canvas) {
        let t = th();
        let c = st().crypto.lock().unwrap().clone();
        cv.text(20.0, 22.0, &cfg::t("CryptoCard.crypto_usd"), semi(8.0), t.sub, W);
        if c.data.is_empty() {
            let msg = if c.error.is_some() { cfg::t("CryptoCard.prices_unavailable") } else { cfg::t("CryptoCard.getting_prices") };
            cv.text(20.0, 70.0, &msg, base(10.0), t.sub, W);
            return;
        }
        let upd = local_clock12(c.fetched) + &if c.error.is_some() { cfg::t("CryptoCard.offline") } else { String::new() };
        cv.text(self.w - 20.0, 22.0, &upd, base(8.0), t.sub, E);
        let n = c.data.len();
        for (i, (sym, price, chg)) in c.data.iter().enumerate() {
            let y = 64.0 + i as f32 * 46.0;
            cv.text(20.0, y, sym, semi(14.0), t.text, W);
            let p = if *price >= 1000.0 { format!("${}", group_thousands(price.round() as u64)) } else { format!("${:.2}", price) };
            cv.text(self.w - 20.0, y - 4.0, &p, semi(15.0), t.text, E);
            let up = *chg >= 0.0;
            let line = cfg::fmt(&cfg::t("CryptoCard.0_1_2f_24h"), &[if up { "\u{25b2}".into() } else { "\u{25bc}".into() }, format!("{:.2}", chg.abs())]);
            cv.text(self.w - 20.0, y + 16.0, &line, base(9.0), if up { t.good } else { t.low }, E);
            if i + 1 < n {
                cv.line(20.0, y + 30.0, self.w - 20.0, y + 30.0, t.line, 1.0, false);
            }
        }
    }

    // ------------------------------------------------------------ sound + brightness
    fn x0(&self) -> f32 {
        62.0
    }
    fn x1(&self) -> f32 {
        self.w - 58.0
    }

    fn draw_control(&mut self, cv: &mut Canvas, now: f64) {
        let t = th();
        let c = st().ctl.lock().unwrap().clone();
        let target = [c.vol.map(|v| v as f32), c.bri.map(|v| v as f32)];
        if c.version != self.ctl_seen {
            self.ctl_seen = c.version;
            for k in 0..2 {
                let cur = self.disp_value(k, now);
                match (target[k], cur) {
                    (Some(tg), Some(cu)) if self.active != Some(k) => {
                        if tg != cu {
                            self.disp_from[k] = cu;
                            self.disp_to[k] = tg;
                            self.disp_t0[k] = now;
                            self.disp[k] = Some(tg);
                        }
                    }
                    _ => {
                        self.disp[k] = target[k];
                        self.disp_from[k] = target[k].unwrap_or(0.0);
                        self.disp_to[k] = target[k].unwrap_or(0.0);
                        self.disp_t0[k] = now - 1.0;
                    }
                }
            }
        }
        cv.text(20.0, 22.0, &cfg::t("ControlCard.sound_brightness"), semi(8.0), t.sub, W);
        for (k, y) in [(0usize, 62.0f32), (1, 100.0)] {
            let level = self.disp_value(k, now);
            if now - self.disp_t0[k] < 0.35 {
                cv.fast(0.1);
            }
            let muted = k == 0 && c.mute;
            if k == 0 {
                speaker(cv, 30.0, y, muted);
            } else {
                sun_icon(cv, 30.0, y);
            }
            let Some(level) = level else {
                cv.text(self.x0(), y, &cfg::t("ControlCard.not_available"), base(9.0), t.sub, W);
                continue;
            };
            let fx = self.x0() + (self.x1() - self.x0()) * level / 100.0;
            cv.line(self.x0(), y, self.x1(), y, t.line, 4.0, true);
            cv.line(self.x0(), y, fx, y, if muted { t.line } else { t.text }, 4.0, true);
            cv.oval(fx - 8.0, y - 8.0, fx + 8.0, y + 8.0, Some(t.text), None);
            let label = if muted { cfg::t("ControlCard.muted") } else { format!("{}%", level.round()) };
            cv.text(self.w - 20.0, y, &label, base(9.0), t.sub, E);
        }
    }

    fn disp_value(&self, k: usize, now: f64) -> Option<f32> {
        let to = self.disp[k]?;
        let p = (((now - self.disp_t0[k]) / 0.3) as f32).clamp(0.0, 1.0);
        Some(if p >= 1.0 { to } else { lerp(self.disp_from[k], self.disp_to[k], ease_out(p)) })
    }

    pub fn slider_set(&mut self, kind: usize, lx: f32) {
        let mut v = (((lx - self.x0()) / (self.x1() - self.x0())).clamp(0.0, 1.0) * 100.0).round() as i32;
        let mut c = st().ctl.lock().unwrap();
        if kind == 1 {
            v = v.max(5); // never let the screen go fully black
            c.bri = Some(v);
            c.pending_bri = Some(v);
        } else {
            c.vol = Some(v);
            c.pending_vol = Some(v);
            if c.mute && v > 0 {
                c.mute = false;
                c.pending_mute = Some(false);
            }
        }
        c.version += 1;
    }

    pub fn slider_begin(&mut self, kind: usize, lx: f32) {
        self.active = Some(kind);
        st().ctl.lock().unwrap().dragging = true;
        self.slider_set(kind, lx);
    }

    pub fn slider_end(&mut self) {
        self.active = None;
        st().ctl.lock().unwrap().dragging = false;
    }

    // ------------------------------------------------------------ verse of the day
    fn pills(&self) -> Vec<(f32, f32, f32, f32, &'static str, f32, f32)> {
        let mut out = vec![];
        let mut x = self.w - 20.0;
        for code in ["ml", "en"] {
            let (x0, x1) = (x - 38.0, x);
            out.push((x0 - 4.0, 6.0, x1 + 4.0, 38.0, code, x0, x1));
            x = x0 - 8.0;
        }
        out
    }

    fn draw_verse(&mut self, cv: &mut Canvas) {
        let t = th();
        let v = st().verse.lock().unwrap().clone();
        let lang = v.lang.as_str();
        cv.text(22.0, 22.0, &cfg::t("VerseCard.verse_of_the_day"), semi(8.0), t.sub, W);
        for (_, _, _, _, code, x0, x1) in self.pills() {
            let active = code == lang;
            cv.rect(x0, 11.0, x1, 33.0, if active { Some(t.text) } else { None }, Some((if active { t.text } else { t.line }, 1.0)));
            let (label, font) = if code == "ml" { ("\u{d2e}\u{d32}", ml_bold(9.0)) } else { ("EN", semi(8.0)) };
            cv.text((x0 + x1) / 2.0, 22.0, label, font, if active { t.dark } else { t.sub }, C);
        }
        let Some((text, reference)) = v.data.get(lang) else {
            let msg = if v.error.is_some() { cfg::t("VerseCard.verse_unavailable_can_t") } else { cfg::t("VerseCard.getting_verse") };
            cv.text(self.w / 2.0, self.h / 2.0 + 8.0, &msg, base(10.0), t.sub, C);
            return;
        };
        let cx = self.w / 2.0;
        let body = format!("\u{201c}{text}\u{201d}");
        let is_ml = lang == "ml";
        let mut chosen = None;
        for size in [14.0, 13.0, 12.0, 11.0, 10.0, 9.0] {
            let font = if is_ml { ml(size) } else { serif_italic(size) };
            let bb = cv.text_wrapped(cx, 66.0, &body, font, t.text, self.w - 64.0, false);
            chosen = Some((font, bb));
            if bb.3 - bb.1 <= self.h - 70.0 {
                break;
            }
        }
        let (font, _) = chosen.unwrap();
        let bb = cv.text_wrapped(cx, 66.0, &body, font, t.text, self.w - 64.0, true);
        let rf = if is_ml { ml_bold(10.0) } else { semi(10.0) };
        cv.text(cx, bb.3 + 14.0, &format!("\u{2014} {reference}"), rf, t.sub, C);
    }

    // ------------------------------------------------------------ quick launch
    fn apps() -> Vec<(String, String, Vec<String>, Option<String>, bool)> {
        cfg::arr("quick_launch")
            .iter()
            .map(|a| {
                let label = a["label"].as_str().unwrap_or("").to_string();
                let glyph = a["glyph"].as_str().filter(|g| !g.is_empty()).map(|g| g.to_string()).unwrap_or_else(|| label.chars().take(2).collect::<String>().to_uppercase());
                let cmd = a["command"].as_array().map(|c| c.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
                (label, glyph, cmd, a["cwd"].as_str().map(|s| s.to_string()), a["console"].as_bool().unwrap_or(false))
            })
            .collect()
    }

    fn tiles(&self, n: usize) -> Vec<(f32, f32, f32, f32)> {
        let slot = self.w / n.max(1) as f32;
        (0..n).map(|i| {
            let cx = slot * (i as f32 + 0.5);
            (cx - slot / 2.0 + 8.0, 4.0, cx + slot / 2.0 - 8.0, self.h - 4.0)
        }).collect()
    }

    fn ring_now(&self, i: usize, now: f64) -> f32 {
        if i >= self.ring_from.len() {
            return 2.0;
        }
        let p = (((now - self.ring_t0[i]) / 0.18) as f32).clamp(0.0, 1.0);
        lerp(self.ring_from[i], self.ring_to[i], ease_out(p))
    }

    pub fn hover(&mut self, pos: Option<(f32, f32)>, now: f64) {
        if self.kind != CardKind::Quick {
            return;
        }
        let n = Self::apps().len();
        if self.ring_from.len() != n {
            self.ring_from = vec![2.0; n];
            self.ring_to = vec![2.0; n];
            self.ring_t0 = vec![now - 1.0; n];
        }
        let new = pos.and_then(|(x, y)| self.tiles(n).iter().position(|(x0, y0, x1, y1)| x >= *x0 && x <= *x1 && y >= *y0 && y <= *y1));
        if new == self.hov {
            return;
        }
        if let Some(o) = self.hov {
            let cur = self.ring_now(o, now);
            self.ring_from[o] = cur;
            self.ring_to[o] = 2.0;
            self.ring_t0[o] = now;
        }
        if let Some(nw) = new {
            let cur = self.ring_now(nw, now);
            self.ring_from[nw] = cur;
            self.ring_to[nw] = 4.5;
            self.ring_t0[nw] = now;
        }
        self.hov = new;
        self.dirty = true;
        self.fast.set(now + 0.3); // animate the ring at full speed
    }

    fn draw_quick(&mut self, cv: &mut Canvas, now: f64) {
        let t = th();
        let apps = Self::apps();
        let n = apps.len();
        if self.ring_from.len() != n {
            self.ring_from = vec![2.0; n];
            self.ring_to = vec![2.0; n];
            self.ring_t0 = vec![now - 1.0; n];
        }
        let slot = self.w / n.max(1) as f32;
        let tile = 46.0;
        for (i, app) in apps.iter().enumerate() {
            let (cx, cy) = (slot * (i as f32 + 0.5), 32.0);
            let rw = self.ring_now(i, now);
            if now - self.ring_t0[i] < 0.25 {
                cv.fast(0.1);
            }
            let mut fill = None;
            if let Some((fi, ft, ok)) = self.flash {
                if fi == i && now - ft < 0.25 {
                    fill = Some(if ok { [255, 255, 255, 255] } else { [255, 90, 79, 255] });
                    cv.fast(0.1);
                }
            }
            cv.oval(cx - tile / 2.0, cy - tile / 2.0, cx + tile / 2.0, cy + tile / 2.0, fill, Some((RING, rw)));
            cv.text(cx, cy, &app.1, semi(13.0), if fill.is_some() { t.dark } else { t.text }, C);
            cv.text(cx, cy + tile / 2.0 + 15.0, &app.0, base(9.0), t.sub, C);
        }
    }

    // ------------------------------------------------------------ servers / sites
    fn checks(&self) -> Vec<serde_json::Value> {
        let kind = if self.kind == CardKind::Servers { "tcp" } else { "http" };
        cfg::arr("servers.checks").into_iter().filter(|c| c["type"].as_str().unwrap_or("http") == kind).collect()
    }

    fn state_of(r: Option<&CheckResult>) -> (Rgba, String) {
        let t = th();
        match r {
            None => (t.line, "...".into()),
            Some(r) if !r.up => (t.low, "DOWN".into()),
            Some(r) => {
                if let Some(c) = r.cert {
                    if c < 14 {
                        return (t.sun, format!("cert {c}d"));
                    }
                }
                let ms = r.ms.unwrap_or(0);
                (if ms > 2000 { t.sun } else { t.good }, format!("{ms} ms"))
            }
        }
    }

    fn dot(&self, cv: &mut Canvas, x: f32, y: f32, colour: Rgba, i: usize, now: f64) {
        let t = th();
        if colour == t.good {
            let r = 4.0 + 1.4 * (0.5 + 0.5 * (now * 2.4 + i as f64 * 0.8).sin() as f32);
            cv.oval(x - r, y - r, x + r, y + r, Some(colour), None);
        } else if colour == t.low {
            let c = if (now * 2.0) as i64 % 2 == 0 { t.low } else { [0x7a, 0x2d, 0x2d, 255] };
            cv.oval(x - 4.0, y - 4.0, x + 4.0, y + 4.0, Some(c), None);
        } else {
            cv.oval(x - 4.0, y - 4.0, x + 4.0, y + 4.0, Some(colour), None);
        }
    }

    fn draw_status(&mut self, cv: &mut Canvas, now: f64) {
        let t = th();
        let s = st().servers.lock().unwrap().clone();
        let mine = self.checks();
        let name_of = |c: &serde_json::Value| c["name"].as_str().unwrap_or("").to_string();
        let up = mine.iter().filter(|c| s.results.get(&name_of(c)).map(|r| r.up).unwrap_or(false)).count();
        let title = if self.kind == CardKind::Servers { cfg::t("ServersCard.servers") } else { cfg::t("SitesCard.sites") };
        cv.text(20.0, 22.0, &title, semi(8.0), t.sub, W);
        cv.text(self.w - 20.0, 22.0, &cfg::fmt(&cfg::t("StatusCard.0_1_up"), &[up.to_string(), mine.len().to_string()]), semi(9.0), if up == mine.len() { t.good } else { t.low }, E);
        if s.updated > 0.0 {
            cv.text(self.w / 2.0, 22.0, &(cfg::t("StatusCard.last_scanned") + &local_clock12(s.updated)), base(8.0), t.sub, C);
        }
        self.rule(cv, 38.0);
        if mine.is_empty() {
            return;
        }
        if self.kind == CardKind::Servers {
            let colw = (self.w - 32.0) / mine.len() as f32;
            for (i, c) in mine.iter().enumerate() {
                let x0 = 16.0 + i as f32 * colw;
                let r = s.results.get(&name_of(c));
                let (colour, info) = Self::state_of(r);
                self.dot(cv, x0 + 8.0, 62.0, colour, i, now);
                cv.text(x0 + 20.0, 62.0, &short(&name_of(c), 12), semi(10.0), if r.map(|r| r.up).unwrap_or(false) { t.text } else { t.sub }, W);
                cv.text(x0 + 20.0, 86.0, c["host"].as_str().unwrap_or(""), base(8.0), t.sub, W);
                cv.text(x0 + 20.0, 110.0, &info, base(9.0), if info == "DOWN" { t.low } else { t.sub }, W);
            }
        } else {
            let ncol = ((self.w / 190.0).floor() as usize).max(1);
            let per = (mine.len() + ncol - 1) / ncol;
            let colw = (self.w - 24.0) / ncol as f32;
            for (i, c) in mine.iter().enumerate() {
                let (col, row) = (i / per, i % per);
                let (x0, y) = (12.0 + col as f32 * colw, 58.0 + row as f32 * 24.0);
                let r = s.results.get(&name_of(c));
                let (colour, info) = Self::state_of(r);
                self.dot(cv, x0 + 12.0, y, colour, i, now);
                cv.text(x0 + 24.0, y, &short(&name_of(c), 15), base(10.0), if r.map(|r| r.up).unwrap_or(false) { t.text } else { t.sub }, W);
                cv.text(x0 + colw - 8.0, y, &info, base(9.0), if info == "DOWN" { t.low } else { t.sub }, E);
            }
        }
    }

    // ------------------------------------------------------------ disks, sun, network, bots
    fn draw_disks(&mut self, cv: &mut Canvas) {
        let t = th();
        let rows = st().disks.lock().unwrap().rows.clone();
        cv.text(20.0, 22.0, &cfg::t("DisksCard.disk_space"), semi(8.0), t.sub, W);
        if rows.is_empty() {
            cv.text(20.0, 56.0, &cfg::t("DisksCard.reading_drives"), base(10.0), t.sub, W);
            return;
        }
        let colw = (self.w - 32.0) / rows.len() as f32;
        for (i, (name, total, used, free)) in rows.iter().enumerate() {
            let x0 = 16.0 + i as f32 * colw;
            let frac = if *total > 0 { *used as f32 / *total as f32 } else { 0.0 };
            let colour = if frac > 0.9 { t.low } else if frac > 0.75 { t.sun } else { t.text };
            cv.text(x0 + 4.0, 52.0, name, semi(11.0), t.text, W);
            cv.text(x0 + colw - 14.0, 52.0, &cfg::fmt(&cfg::t("DisksCard.0_0f_gb_free"), &[group_thousands((*free as f64 / 1073741824.0).round() as u64)]), base(9.0), t.sub, E);
            cv.line(x0 + 4.0, 70.0, x0 + colw - 14.0, 70.0, t.line, 4.0, true);
            cv.line(x0 + 4.0, 70.0, x0 + 4.0 + ((colw - 18.0) * frac).max(0.5), 70.0, colour, 4.0, true);
        }
    }

    fn draw_sun(&mut self, cv: &mut Canvas) {
        let t = th();
        let d = st().weather.lock().unwrap().data.clone();
        cv.text(20.0, 22.0, &cfg::t("SunCard.sunrise_sunset"), semi(8.0), t.sub, W);
        let hm_of = |s: &str| -> Option<(u32, u32)> { Some((s.get(11..13)?.parse().ok()?, s.get(14..16)?.parse().ok()?)) };
        let Some(d) = d.filter(|d| !d.sunrise.is_empty() && !d.sunset.is_empty()) else {
            cv.text(20.0, 46.0, &cfg::t("SunCard.waiting_for_weather_data"), base(10.0), t.sub, W);
            return;
        };
        let (Some(sr), Some(ss)) = (hm_of(&d.sunrise), hm_of(&d.sunset)) else { return };
        let (srh, ssh) = (sr.0 as f64 + sr.1 as f64 / 60.0, ss.0 as f64 + ss.1 as f64 / 60.0);
        let here = d.now + (now_f() - d.fetched) / 3600.0;
        let frac = ((here - srh) / (ssh - srh).max(0.1)).clamp(0.0, 1.0) as f32;
        let day = ssh - srh;
        cv.text(20.0, 44.0, &format!("\u{2191} {}", clock12(sr.0, sr.1)), semi(12.0), t.text, W);
        cv.text(self.w / 2.0, 44.0, &cfg::fmt(&cfg::t("SunCard.0_h_1_02d"), &[(day as i64).to_string(), format!("{:02}", ((day % 1.0) * 60.0) as i64)]), base(9.0), t.sub, C);
        cv.text(self.w - 20.0, 44.0, &format!("\u{2193} {}", clock12(ss.0, ss.1)), semi(12.0), t.text, E);
        let (x0, x1, y) = (20.0, self.w - 20.0, 55.0);
        cv.line(x0, y, x1, y, t.line, 3.0, true);
        cv.line(x0, y, x0 + (x1 - x0) * frac, y, t.sun, 3.0, true);
        let sx = x0 + (x1 - x0) * frac;
        cv.oval(sx - 5.0, y - 5.0, sx + 5.0, y + 5.0, Some(if frac > 0.0 && frac < 1.0 { t.sun } else { t.line }), None);
    }

    fn draw_net(&mut self, cv: &mut Canvas) {
        let t = th();
        let n = st().net.lock().unwrap().clone();
        cv.text(20.0, 22.0, &cfg::t("NetCard.network"), semi(8.0), t.sub, W);
        cv.text(20.0, 44.0, &format!("\u{2193} {}", rate(n.down.last().cloned().unwrap_or(0.0))), semi(12.0), t.text, W);
        cv.text(150.0, 44.0, &format!("\u{2191} {}", rate(n.up.last().cloned().unwrap_or(0.0))), semi(12.0), t.sub, W);
        let (gx0, gx1, gy0, gy1) = (270.0f32, self.w - 20.0, 30.0f32, 54.0f32);
        if n.down.len() > 1 {
            let top = (50.0 * 1024.0f64).max(n.down.iter().cloned().fold(0.0, f64::max)).max(n.up.iter().cloned().fold(0.0, f64::max));
            for (series, colour) in [(&n.up, t.line), (&n.down, t.text)] {
                let pts: Vec<(f32, f32)> = series.iter().enumerate().map(|(i, v)| (gx0 + (gx1 - gx0) * i as f32 / 59.0, gy1 - (gy1 - gy0) * (*v / top) as f32)).collect();
                cv.polyline(&pts, colour, 2.0, true);
            }
        }
    }

    fn draw_bots(&mut self, cv: &mut Canvas, now: f64) {
        let t = th();
        let b = st().bots.lock().unwrap().clone();
        let items = cfg::arr("bots.items");
        let running = items.iter().filter(|it| b.rows.get(it["service"].as_str().unwrap_or("")).map(|r| r.state == "active").unwrap_or(false)).count();
        cv.text(20.0, 22.0, &cfg::t("BotsCard.bots"), semi(8.0), t.sub, W);
        if b.rows.is_empty() {
            let (msg, col) = if b.error.is_some() { (cfg::t("BotsCard.can_t_reach_server"), t.low) } else { (cfg::t("BotsCard.checking"), t.sub) };
            cv.text(self.w - 20.0, 22.0, &msg, base(9.0), col, E);
        } else {
            let stale = if b.error.is_some() { cfg::t("BotsCard.offline") } else { String::new() };
            let ok = running == items.len() && stale.is_empty();
            cv.text(self.w - 20.0, 22.0, &cfg::fmt(&cfg::t("BotsCard.0_1_running_2"), &[running.to_string(), items.len().to_string(), stale]), semi(9.0), if ok { t.good } else { t.low }, E);
        }
        if b.updated > 0.0 {
            cv.text(self.w / 2.0, 22.0, &(cfg::t("BotsCard.last_scanned") + &local_clock12(b.updated)), base(8.0), t.sub, C);
        }
        self.rule(cv, 38.0);
        let ncol = ((self.w / 150.0).floor() as usize).max(2);
        let per = (items.len() + ncol - 1) / ncol.max(1);
        let colw = (self.w - 40.0) / ncol as f32;
        for (i, it) in items.iter().enumerate() {
            let (col, row) = (i / per.max(1), i % per.max(1));
            let (x0, y) = (20.0 + col as f32 * colw, 62.0 + row as f32 * 24.0);
            let r = b.rows.get(it["service"].as_str().unwrap_or(""));
            let (colour, info) = match r {
                None => (t.line, String::new()),
                Some(r) if r.state == "active" => (t.good, r.up_s.map(age).unwrap_or_default()),
                Some(r) => (t.low, r.state.clone()),
            };
            self.dot(cv, x0 + 4.0, y, colour, i, now);
            cv.text(x0 + 14.0, y, &short(it["name"].as_str().unwrap_or(""), 10), base(9.0), if colour == t.good { t.text } else { t.sub }, W);
            cv.text(x0 + colw - 8.0, y, &info, base(8.0), if colour == t.low { t.low } else { t.sub }, E);
        }
    }

    // ------------------------------------------------------------ mouse
    /// What is under (lx, ly) given in drawing coordinates (the card's own units, header cut included).
    pub fn hit(&self, lx: f32, ly: f32) -> Option<Action> {
        let inside = |x0: f32, y0: f32, x1: f32, y1: f32| lx >= x0 && lx <= x1 && ly >= y0 && ly <= y1;
        match self.kind {
            CardKind::Music => {
                for (x0, y0, x1, y1, a) in self.music_buttons() {
                    if inside(x0, y0, x1, y1) {
                        return Some(Action::Media(a));
                    }
                }
                None
            }
            CardKind::Clipboard => self.clip_rows().into_iter().find(|r| inside(r.0, r.1, r.2, r.3)).map(|r| r.4),
            CardKind::Verse => self.pills().into_iter().find(|p| inside(p.0, p.1, p.2, p.3)).map(|p| Action::Lang(p.4)),
            CardKind::Quick => {
                let n = Self::apps().len();
                self.tiles(n).iter().position(|(x0, y0, x1, y1)| inside(*x0, *y0, *x1, *y1)).map(Action::Launch)
            }
            CardKind::Control => {
                let c = st().ctl.lock().unwrap().clone();
                for (k, y) in [(0usize, 62.0f32), (1, 100.0)] {
                    if (ly - y).abs() <= 15.0 {
                        let have = if k == 0 { c.vol.is_some() } else { c.bri.is_some() };
                        if lx >= self.x0() - 10.0 && lx <= self.x1() + 10.0 && have {
                            return Some(Action::Slider(k));
                        }
                        if k == 0 && (14.0..=48.0).contains(&lx) {
                            return Some(Action::Mute);
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn perform(&mut self, a: Action, now: f64) {
        self.dirty = true;
        self.fast.set(now + 0.4);
        match a {
            Action::Media(m) => {
                if st().media.lock().unwrap().data.is_some() {
                    media_command(m);
                }
            }
            Action::ClipClear => self.clip_items.clear(),
            Action::ClipDel(i) => {
                if i < self.clip_items.len() {
                    let gone = self.clip_items.remove(i);
                    if self.clip_last.as_deref() == Some(&gone) {
                        self.clip_last = None; // so copying it again later is picked up
                    }
                }
            }
            Action::ClipCopy(i) => {
                if let Some(text) = self.clip_items.get(i).cloned() {
                    set_clipboard_text(&text);
                    self.clip_last = Some(text);
                    self.clip_copied = Some((i, now));
                }
            }
            Action::Lang(l) => {
                if st().verse.lock().unwrap().lang != l {
                    set_verse_lang(l);
                }
            }
            Action::Launch(i) => {
                let apps = Self::apps();
                if let Some((_, _, cmd, cwd, console)) = apps.get(i) {
                    let ok = launch(cmd, cwd.as_deref(), *console);
                    self.flash = Some((i, now, ok));
                }
            }
            Action::Mute => {
                let mut c = st().ctl.lock().unwrap();
                c.mute = !c.mute;
                c.pending_mute = Some(c.mute);
                c.version += 1;
            }
            Action::Slider(_) => {}
        }
    }
}

fn launch(cmd: &[String], cwd: Option<&str>, console: bool) -> bool {
    use std::os::windows::process::CommandExt;
    let Some((exe, args)) = cmd.split_first() else { return false };
    let mut c = std::process::Command::new(exe);
    c.args(args).creation_flags(if console { NEW_CONSOLE } else { NO_WINDOW });
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    c.spawn().is_ok()
}

fn group_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn speaker(cv: &mut Canvas, x: f32, y: f32, muted: bool) {
    let t = th();
    let col = if muted { t.sub } else { t.text };
    cv.polygon(&[(x - 9.0, y - 3.0), (x - 4.0, y - 3.0), (x + 2.0, y - 8.0), (x + 2.0, y + 8.0), (x - 4.0, y + 3.0), (x - 9.0, y + 3.0)], col);
    if muted {
        cv.line(x + 5.0, y - 5.0, x + 13.0, y + 5.0, t.low, 2.0, true);
        cv.line(x + 13.0, y - 5.0, x + 5.0, y + 5.0, t.low, 2.0, true);
    } else {
        cv.arc(x - 2.0, y - 6.0, x + 8.0, y + 6.0, -50.0, 100.0, t.text, 2.0);
        cv.arc(x - 4.0, y - 10.0, x + 12.0, y + 10.0, -50.0, 100.0, t.text, 2.0);
    }
}

fn sun_icon(cv: &mut Canvas, x: f32, y: f32) {
    let t = th();
    cv.oval(x - 4.0, y - 4.0, x + 4.0, y + 4.0, Some(t.sun), None);
    for i in 0..8 {
        let a = (i as f32 * 45.0).to_radians();
        cv.line(x + a.cos() * 7.0, y + a.sin() * 7.0, x + a.cos() * 10.0, y + a.sin() * 10.0, t.sun, 2.0, true);
    }
}

// ---------------------------------------------------------------- weather icon
fn cloud(cv: &mut Canvas, cx: f32, cy: f32, s: f32, off: f32) {
    let t = th();
    let (x0, x1, y1) = (cx - s / 2.0 + off, cx + s / 2.0 + off, cy + s * 0.25);
    let cx = cx + off;
    for (ox, oy, rr) in [(x0 + s * 0.2, y1 - s * 0.2, s * 0.2), (x1 - s * 0.2, y1 - s * 0.2, s * 0.2), (cx - s * 0.1, y1 - s * 0.36, s * 0.3), (cx + s * 0.16, y1 - s * 0.3, s * 0.22)] {
        cv.oval(ox - rr, oy - rr, ox + rr, oy + rr, Some(t.cloud), None);
    }
    cv.rect(x0 + s * 0.2, y1 - s * 0.4, x1 - s * 0.2, y1, Some(t.cloud), None);
}

fn sun(cv: &mut Canvas, cx: f32, cy: f32, s: f32, now: f64) {
    let t = th();
    let r = s * 0.24;
    cv.oval(cx - r, cy - r, cx + r, cy + r, Some(t.sun), None);
    let rot = ((now * 12.0) % 360.0) as f32;
    for i in 0..8 {
        let a = (i as f32 * 45.0 + rot).to_radians();
        cv.line(cx + a.cos() * r * 1.55, cy + a.sin() * r * 1.55, cx + a.cos() * r * 2.05, cy + a.sin() * r * 2.05, t.sun, (s * 0.05).round().max(2.0), true);
    }
}

pub fn draw_weather_icon(cv: &mut Canvas, cx: f32, cy: f32, s: f32, code: i64, now: f64) {
    let t = th();
    let off = ((now * 0.9).sin() * 2.5) as f32;
    match code {
        0 | 1 => sun(cv, cx, cy, s * 1.1, now),
        2 => {
            sun(cv, cx - s * 0.18, cy - s * 0.16, s * 0.9, now);
            cloud(cv, cx + s * 0.1, cy + s * 0.12, s * 0.8, off);
        }
        3 | 45 | 48 => cloud(cv, cx, cy, s, off),
        71 | 73 | 75 | 77 | 85 | 86 => {
            cloud(cv, cx, cy - s * 0.12, s * 0.85, off);
            for (i, dx) in [-0.25f32, 0.0, 0.25].iter().enumerate() {
                let ph = i as f64 / 3.0;
                let k = ((now * 0.7 + ph) % 1.0) as f32;
                let (fx, fy) = (cx + s * dx + ((now * 2.0 + ph * 6.0).sin() * 3.0) as f32, cy + s * 0.28 + k * 14.0);
                cv.oval(fx - 2.5, fy - 2.5, fx + 2.5, fy + 2.5, Some(t.snow), None);
            }
        }
        c if c >= 95 => {
            cloud(cv, cx, cy - s * 0.12, s * 0.85, off);
            cv.polygon(&[(cx + 2.0, cy + s * 0.02), (cx - 8.0, cy + s * 0.3), (cx, cy + s * 0.3), (cx - 4.0, cy + s * 0.5), (cx + 10.0, cy + s * 0.22), (cx + 2.0, cy + s * 0.22)], t.sun);
        }
        _ => {
            cloud(cv, cx, cy - s * 0.12, s * 0.85, off);
            for (i, dx) in [-0.25f32, 0.0, 0.25].iter().enumerate() {
                let ph = i as f64 / 3.0;
                let k = ((now * 1.3 + ph) % 1.0) as f32;
                let (x, y) = (cx + s * dx, cy + s * 0.2);
                cv.line(x + 3.0 - k * 3.0, y + k * 15.0, x - k * 3.0, y + k * 15.0 + 6.0 * (1.0 - k * 0.5), t.rain, 3.0, true);
            }
        }
    }
}

#[allow(dead_code)]
pub fn unused(_: HashMap<String, String>) {}

