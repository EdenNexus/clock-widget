//! The window and the layout: one layered, click-through-between-cards window holding every card,
//! kept at the bottom of the window stack (never covers your apps), draggable as a whole.
use crate::cards::{th, Action, Card, CardKind};
use crate::config as cfg;
use crate::core::now_f;
use crate::gfx::*;
use std::cell::RefCell;
use tiny_skia::{Pixmap, PixmapPaint, Transform};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_MOUSELEAVE: u32 = 0x02A3;

pub struct Pane {
    pub title: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub struct Layout {
    pub cards: Vec<Card>,
    pub panes: Vec<Pane>,
    pub x: f32, // window top-left in logical units (screen space)
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

fn spec(key: &str) -> Option<(CardKind, f32, f32, f32)> {
    use CardKind::*;
    Some(match key {
        "music" => (Music, 248.0, 170.0, 10.0),
        "sound_brightness" => (Control, 248.0, 126.0, 10.0),
        "battery" => (Battery, 248.0, 54.0, 0.0),
        "wifi" => (Wifi, 248.0, 54.0, 0.0),
        "devices" => (Devices, 248.0, 150.0, 10.0),
        "disks" => (Disks, 458.0, 86.0, 10.0),
        "sun" => (Sun, 458.0, 62.0, 10.0),
        "network" => (Net, 458.0, 62.0, 10.0),
        "clipboard" => (Clipboard, 248.0, 206.0, 10.0),
        "screen_time" => (ScreenTime, 248.0, 196.0, 10.0),
        "bots" => (Bots, 360.0, 220.0, 10.0),
        "verse" => (Verse, 512.0, 118.0, 0.0),
        "quick_launch" => (Quick, 512.0, 92.0, 0.0),
        "processes" => (Process, 512.0, 186.0, 10.0),
        "servers" => (Servers, 248.0, 220.0, 10.0),
        "sites" => (Sites, 248.0, 220.0, 10.0),
        "crypto" => (Crypto, 248.0, 156.0, 0.0),
        _ => return None,
    })
}

fn on(key: &str) -> bool {
    cfg::get("cards").get(key).and_then(|v| v.as_bool()).unwrap_or(true)
}

fn count_checks(kind: &str) -> usize {
    cfg::arr("servers.checks").iter().filter(|c| c["type"].as_str().unwrap_or("http") == kind).count()
}

pub fn is_on(key: &str) -> bool {
    on(key)
}

/// Where every card goes, worked out the same way the old widget did.
pub fn build(s_total: f32, screen_w: f32, screen_h: f32) -> Layout {
    let gap = cfg::i("look.gap", 16) as f32;
    let margin = cfg::i("look.margin", 24) as f32;
    let clocks = cfg::arr("clocks");
    let main_size = clocks.first().and_then(|c| c["size"].as_f64()).unwrap_or(240.0) as f32;
    let small: Vec<_> = clocks.iter().skip(1).cloned().collect();
    let full_w = 2.0 * main_size + gap;
    let col_w = main_size;
    let panel_on = cfg::b("panel.enabled", false);
    let pad = if panel_on { cfg::f("panel.pad", 14.0) as f32 } else { 0.0 };
    let head = if panel_on { 20.0 } else { 0.0 };
    let pane_w = full_w + 2.0 * pad;
    let pg = if panel_on { (gap / 2.0).floor().max(2.0) } else { gap };
    let columns = cfg::arr("layout.columns");
    let ncols = columns.len().max(1) as f32;
    let total_w = ncols * pane_w + (ncols - 1.0) * pg;
    let (sw_l, sh_l) = (screen_w / s_total, screen_h / s_total);
    let pos = cfg::get("position");
    let (ox, oy) = match (pos["x"].as_f64(), pos["y"].as_f64()) {
        (Some(px), Some(py)) => (
            ((px / s_total as f64) as i64).min((sw_l - total_w) as i64).max(0) as f32,
            ((py / s_total as f64) as i64).min((sh_l - 300.0) as i64).max(0) as f32,
        ),
        _ => (margin, margin),
    };

    // heights worked out from their rows; the rest come from card_heights (minus the header cut)
    let cw3 = full_w;
    let n_site = count_checks("http");
    let items = cfg::arr("bots.items").len();
    let proc_rows = cfg::i("processes.rows", 5) as f32;
    let rows_site = ((n_site as f32) / ((cw3 / 190.0).floor().max(1.0))).ceil();
    let rows_bot = ((items as f32) / ((cw3 / 150.0).floor().max(2.0))).ceil();
    let computed = |key: &str| -> Option<f32> {
        match key {
            "bots" => Some(38.0 + rows_bot * 24.0 + 20.0),
            "sites" => Some(38.0 + rows_site * 24.0 + 20.0),
            "processes" => Some(62.0 + (proc_rows - 1.0) * 25.0 + 18.0),
            _ => None,
        }
    };
    let card_h = |key: &str, default_h: f32, top_cut: f32| -> f32 {
        let h = computed(key).or_else(|| cfg::get("card_heights").get(key).and_then(|v| v.as_f64()).map(|v| v as f32));
        match h {
            Some(h) => h - top_cut,
            None => default_h,
        }
    };

    let mut cards: Vec<Card> = vec![];
    let mut panes: Vec<(String, f32, f32, f32, f32)> = vec![];

    for (ci, column) in columns.iter().enumerate() {
        let cx0 = ox + ci as f32 * (pane_w + pg);
        let mut y = oy;
        for g in column.as_array().cloned().unwrap_or_default() {
            let title = cfg::t(g["title"].as_str().unwrap_or(""));
            let (px, py) = (cx0, y);
            let (bx, by) = (px + pad, py + pad + head);
            let (w, h);
            if g["builder"].as_str() == Some("time") {
                // clocks, calendar, weather
                cards.push(Card::clock(
                    clocks.first().and_then(|c| c["label"].as_str()).unwrap_or(""),
                    clocks.first().and_then(|c| c["timezone"].as_str()).and_then(|z| z.parse().ok()),
                    main_size, bx, by, None,
                ));
                let n = small.len().max(1) as f32;
                let ch = ((main_size - gap * (n - 1.0)) / n).floor();
                for (i, c) in small.iter().enumerate() {
                    cards.push(Card::clock(
                        c["label"].as_str().unwrap_or(""),
                        c["timezone"].as_str().and_then(|z| z.parse().ok()),
                        ch, bx + main_size + gap, by + i as f32 * (ch + gap), Some(col_w),
                    ));
                }
                let ty = by + main_size + gap;
                cards.push(Card::new(CardKind::Calendar, bx, ty, col_w, 294.0, 0.0));
                cards.push(Card::new(CardKind::Weather, bx + col_w + gap, ty, col_w, 294.0, 0.0));
                w = full_w;
                h = main_size + gap + 294.0;
            } else {
                let mut yy = by;
                let mut any = false;
                for row in g["rows"].as_array().cloned().unwrap_or_default() {
                    let keys: Vec<String> = row.as_array().cloned().unwrap_or_default().iter().filter_map(|k| k.as_str().map(|s| s.to_string())).collect();
                    let specs: Vec<(String, CardKind, f32, f32, f32)> = keys
                        .iter()
                        .filter_map(|k| spec(k).map(|(kind, w, h, cut)| (k.clone(), kind, w, card_h(k, h, cut), cut)))
                        .filter(|(k, kind, ..)| {
                            on(k)
                                && (*kind != CardKind::Quick || !cfg::arr("quick_launch").is_empty())
                                && (*kind != CardKind::Servers || count_checks("tcp") > 0)
                                && (*kind != CardKind::Sites || count_checks("http") > 0)
                                && (*kind != CardKind::Verse || !cfg::s("verse.api_url", "").is_empty())
                                && (*kind != CardKind::Bots || (!cfg::arr("bots.items").is_empty() && !cfg::s("bots.ssh_host", "").is_empty()))
                        })
                        .collect();
                    if specs.is_empty() {
                        continue;
                    }
                    let rh = specs.iter().map(|s| s.3).fold(0.0, f32::max);
                    let n = specs.len() as f32;
                    let cw = ((full_w - gap * (n - 1.0)) / n).floor();
                    for (i, (_, kind, _, _, cut)) in specs.iter().enumerate() {
                        cards.push(Card::new(*kind, bx + i as f32 * (cw + gap), yy, cw, rh, *cut));
                    }
                    yy += rh + gap;
                    any = true;
                }
                if any {
                    w = full_w;
                    h = yy - gap - by;
                } else {
                    w = 0.0;
                    h = 0.0;
                }
            }
            if w == 0.0 {
                continue;
            }
            panes.push((title, px, py, w + 2.0 * pad, h + 2.0 * pad + head));
            y += h + 2.0 * pad + head + pg;
        }
    }

    let mut x0 = f32::MAX;
    let mut y0 = f32::MAX;
    let mut x1 = 0.0f32;
    let mut y1 = 0.0f32;
    for c in &cards {
        x0 = x0.min(c.x);
        y0 = y0.min(c.y);
        x1 = x1.max(c.x + c.w);
        y1 = y1.max(c.y + c.h);
    }
    if panel_on {
        for p in &panes {
            x0 = x0.min(p.1);
            y0 = y0.min(p.2);
            x1 = x1.max(p.1 + p.3);
            y1 = y1.max(p.2 + p.4);
        }
    }
    for c in cards.iter_mut() {
        c.x -= x0;
        c.y -= y0;
    }
    let panes = if panel_on {
        panes.into_iter().map(|(title, x, y, w, h)| Pane { title, x: x - x0, y: y - y0, w, h }).collect()
    } else {
        vec![]
    };
    Layout { cards, panes, x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

// ---------------------------------------------------------------- the app
pub struct App {
    pub layout: Layout,
    pub fonts: Fonts,
    pub wall: Option<Wall>,
    pub glass: Pixmap,
    pub frame: Pixmap,
    pub s: f32,
    pub s_cfg: f32,
    pub dpi: f32,
    pub pw: u32,
    pub ph: u32,
    pub win_x: i32,
    pub win_y: i32,
    pub start: f64,
    pub last_render: f64,
    pub hwnd: HWND,
    pub dib: HBITMAP,
    pub mem_dc: HDC,
    pub bits: *mut u8,
    // mouse
    press: Option<Press>,
    hover_card: Option<usize>,
    last_move: f64,
    // z-order
    last_fg: HWND,
    on_desktop: bool,
    ticks: u64,
    faded: bool,
    full: bool, // repaint every card on the next tick (after the glass was re-frosted)
}

struct Press {
    cursor: (i32, i32),
    win: (i32, i32),
    card: usize,
    hit: Option<Action>,
    moved: bool,
}

fn glass_styles() -> (GlassStyle, GlassStyle, [u8; 3]) {
    let card = GlassStyle {
        radius: cfg::f("look.glass_radius", 28.0) as f32,
        darken: cfg::f("look.glass_darken", 0.3) as f32,
        frost: cfg::f("look.glass_frost", 0.1) as f32,
        sheen: cfg::f("look.glass_sheen", 0.2) as f32,
        edge: cfg::i("look.glass_edge", 120).clamp(0, 255) as u8,
    };
    let pane = GlassStyle {
        radius: cfg::f("panel.radius", 40.0) as f32,
        darken: cfg::f("panel.darken", 0.42) as f32,
        frost: cfg::f("panel.frost", 0.05) as f32,
        sheen: cfg::f("panel.sheen", 0.14) as f32,
        edge: cfg::i("panel.edge", 110).clamp(0, 255) as u8,
    };
    let t = cfg::arr("look.glass_tint");
    let tint = [
        t.first().and_then(|v| v.as_u64()).unwrap_or(24) as u8,
        t.get(1).and_then(|v| v.as_u64()).unwrap_or(34) as u8,
        t.get(2).and_then(|v| v.as_u64()).unwrap_or(48) as u8,
    ];
    (card, pane, tint)
}

impl App {
    pub fn new(screen_w: u32, screen_h: u32, dpi: f32) -> App {
        let s_cfg = (cfg::f("look.scale", 1.0) as f32).clamp(0.3, 1.5);
        let s = s_cfg * dpi;
        let layout = build(s, screen_w as f32, screen_h as f32);
        let (pw, ph) = (((layout.w * s).ceil() as u32).max(1), ((layout.h * s).ceil() as u32).max(1));
        let wall = load_wall(screen_w, screen_h, cfg::f("look.glass_blur", 18.0) as f32 * s_cfg);
        let mut app = App {
            fonts: Fonts::new(),
            wall,
            glass: Pixmap::new(pw, ph).unwrap(),
            frame: Pixmap::new(pw, ph).unwrap(),
            s,
            s_cfg,
            dpi,
            pw,
            ph,
            win_x: (layout.x * s).round() as i32,
            win_y: (layout.y * s).round() as i32,
            layout,
            start: now_f(),
            last_render: 0.0,
            hwnd: std::ptr::null_mut(),
            dib: std::ptr::null_mut(),
            mem_dc: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            press: None,
            hover_card: None,
            last_move: 0.0,
            last_fg: std::ptr::null_mut(),
            on_desktop: false,
            ticks: 0,
            faded: false,
            full: false,
        };
        app.rebuild_glass();
        app
    }

    /// Frost every card for the spot it sits on right now.
    pub fn rebuild_glass(&mut self) {
        let (card_style, pane_style, tint) = glass_styles();
        let mut g = Pixmap::new(self.pw, self.ph).unwrap();
        let paint = PixmapPaint::default();
        for p in &self.layout.panes {
            let (x, y) = ((p.x * self.s).round() as i32, (p.y * self.s).round() as i32);
            let (w, h) = ((p.w * self.s).round() as u32, (p.h * self.s).round() as u32);
            let pm = make_glass(self.wall.as_ref(), w, h, self.win_x + x, self.win_y + y, &pane_style, tint, self.s);
            g.draw_pixmap(x, y, pm.as_ref(), &paint, Transform::identity(), None);
        }
        for c in &self.layout.cards {
            let (x, y) = ((c.x * self.s).round() as i32, (c.y * self.s).round() as i32);
            let (w, h) = ((c.w * self.s).round() as u32, (c.h * self.s).round() as u32);
            let pm = make_glass(self.wall.as_ref(), w, h, self.win_x + x, self.win_y + y, &card_style, tint, self.s);
            g.draw_pixmap(x, y, pm.as_ref(), &paint, Transform::identity(), None);
        }
        self.glass = g;
    }

    /// Full repaint (first frame, after a move, snapshots).
    pub fn render(&mut self) {
        self.update(true);
    }

    /// Repaint the cards that are due; returns the changed rectangle (x, y, w, h) in window pixels.
    pub fn update(&mut self, force_all: bool) -> Option<(i32, i32, i32, i32)> {
        let now = now_f();
        self.last_render = now;
        let t = th();
        let (s, s_cfg, dpi) = (self.s, self.s_cfg, self.dpi);
        let App { layout, frame, glass, fonts, pw, ph, .. } = self;
        let mut dirty: Option<(i32, i32, i32, i32)> = None;
        if force_all {
            frame.data_mut().copy_from_slice(glass.data());
            let unused = std::cell::Cell::new(0.0);
            for p in &layout.panes {
                let mut cv = Canvas { pm: frame, fonts, s, s_cfg, dpi, ox: p.x * s, oy: p.y * s, ydelta: 0.0, fast_until: &unused };
                let pad = cfg::f("panel.pad", 14.0) as f32;
                cv.text(pad + 8.0, pad + 12.0, &p.title.to_uppercase(), semi(9.0), t.text, Anchor::W);
            }
            for c in layout.cards.iter_mut() {
                c.dirty = true;
            }
            dirty = Some((0, 0, *pw as i32, *ph as i32));
        }
        for c in layout.cards.iter_mut() {
            if !c.due(now) {
                continue;
            }
            let (x, y, w, h) = ((c.x * s).round() as i32, (c.y * s).round() as i32, (c.w * s).round() as i32, (c.h * s).round() as i32);
            if !force_all {
                // put the glass back under the card, then draw it again
                let (fw, gd) = (*pw as usize * 4, glass.data());
                let fd = frame.data_mut();
                for row in y.max(0)..(y + h).min(*ph as i32) {
                    let (a, b) = (row as usize * fw + x.max(0) as usize * 4, row as usize * fw + (x + w).min(*pw as i32) as usize * 4);
                    fd[a..b].copy_from_slice(&gd[a..b]);
                }
                dirty = Some(match dirty {
                    None => (x, y, w, h),
                    Some((dx, dy, dw, dh)) => {
                        let (nx, ny) = (dx.min(x), dy.min(y));
                        (nx, ny, (dx + dw).max(x + w) - nx, (dy + dh).max(y + h) - ny)
                    }
                });
            }
            let fast = c.fast.clone();
            let mut cv = Canvas { pm: frame, fonts, s, s_cfg, dpi, ox: x as f32, oy: y as f32, ydelta: 0.0, fast_until: &fast };
            c.draw(&mut cv, now);
        }
        dirty
    }
    // ------------------------------------------------------------ Win32
    pub fn create_window(&mut self) {
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let class: Vec<u16> = "RustClockDashboard\0".encode_utf16().collect();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc);
            let title: Vec<u16> = "Desktop dashboard\0".encode_utf16().collect();
            self.hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(), title.as_ptr(), WS_POPUP,
                self.win_x, self.win_y, self.pw as i32, self.ph as i32,
                std::ptr::null_mut(), std::ptr::null_mut(), hinst, std::ptr::null(),
            );
            let screen = GetDC(std::ptr::null_mut());
            self.mem_dc = CreateCompatibleDC(screen);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = self.pw as i32;
            bmi.bmiHeader.biHeight = -(self.ph as i32); // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            self.dib = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            self.bits = bits as *mut u8;
            SelectObject(self.mem_dc, self.dib);
            ReleaseDC(std::ptr::null_mut(), screen);
            SetTimer(self.hwnd, 1, 16, None);
        }
        self.present(0);
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(self.hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
        }
    }

    /// Copy (part of) the frame to the layered window (premultiplied BGRA).
    pub fn present(&mut self, alpha: u8) {
        self.present_rect(alpha, Some((0, 0, self.pw as i32, self.ph as i32)));
    }

    pub fn present_rect(&mut self, alpha: u8, rect: Option<(i32, i32, i32, i32)>) {
        let Some((rx, ry, rw, rh)) = rect else { return };
        if self.bits.is_null() {
            return;
        }
        let (pw, ph) = (self.pw as i32, self.ph as i32);
        let (x0, y0, x1, y1) = (rx.max(0), ry.max(0), (rx + rw).min(pw), (ry + rh).min(ph));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let src = self.frame.data();
        unsafe {
            let dst = std::slice::from_raw_parts_mut(self.bits, src.len());
            for row in y0..y1 {
                let (a, b) = ((row * pw + x0) as usize * 4, (row * pw + x1) as usize * 4);
                for (d, s) in dst[a..b].chunks_exact_mut(4).zip(src[a..b].chunks_exact(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = s[3];
                }
            }
            let size = SIZE { cx: pw, cy: ph };
            let from = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: if alpha == 0 { 255 } else { alpha }, AlphaFormat: AC_SRC_ALPHA as u8 };
            let dirty = windows_sys::Win32::Foundation::RECT { left: x0, top: y0, right: x1, bottom: y1 };
            let screen = GetDC(std::ptr::null_mut());
            let info = UPDATELAYEREDWINDOWINFO {
                cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                hdcDst: screen,
                pptDst: std::ptr::null(),
                psize: &size,
                hdcSrc: self.mem_dc,
                pptSrc: &from,
                crKey: 0,
                pblend: &blend,
                dwFlags: ULW_ALPHA,
                prcDirty: &dirty,
            };
            UpdateLayeredWindowIndirect(self.hwnd, &info);
            ReleaseDC(std::ptr::null_mut(), screen);
        }
    }
    fn keep_on_desktop(&self) {
        unsafe {
            if IsIconic(self.hwnd) != 0 || IsWindowVisible(self.hwnd) == 0 {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            SetWindowPos(self.hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
        }
    }

    fn class_of(h: HWND) -> String {
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), 64) } as usize;
        String::from_utf16_lossy(&buf[..n])
    }

    fn on_timer(&mut self) {
        let now = now_f();
        self.ticks += 1;
        // z-order: bottom of the stack, except while the bare desktop has focus (Win+D) when we stay visible on top
        if self.ticks % 7 == 0 {
            let fg = unsafe { GetForegroundWindow() };
            if fg != self.last_fg || self.ticks % 300 == 0 {
                self.last_fg = fg;
                let on_desktop = {
                    let c = Self::class_of(fg);
                    c == "Progman" || c == "WorkerW"
                };
                if on_desktop != self.on_desktop {
                    self.on_desktop = on_desktop;
                    unsafe {
                        SetWindowPos(self.hwnd, if on_desktop { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
                    }
                }
                if !on_desktop {
                    self.keep_on_desktop();
                }
            }
        }
        let fade = (now - self.start) / 0.6;
        if fade < 1.0 {
            // fading in: repaint everything that is due and push the whole frame at the new opacity
            self.update(false);
            self.present_rect((255.0 * fade.max(0.02)) as u8, Some((0, 0, self.pw as i32, self.ph as i32)));
            self.faded = false;
        } else if self.full {
            self.full = false;
            self.update(true);
            self.present_rect(255, Some((0, 0, self.pw as i32, self.ph as i32)));
        } else {
            let r = self.update(false);
            if !self.faded {
                self.faded = true;
                self.present_rect(255, Some((0, 0, self.pw as i32, self.ph as i32)));
            } else {
                self.present_rect(255, r);
            }
        }
    }
    fn card_at(&self, x: i32, y: i32) -> Option<(usize, f32, f32)> {
        let (fx, fy) = (x as f32, y as f32);
        for (i, c) in self.layout.cards.iter().enumerate() {
            let (cx, cy, cw, ch) = ((c.x * self.s).round(), (c.y * self.s).round(), c.w * self.s, c.h * self.s);
            if fx >= cx && fx < cx + cw && fy >= cy && fy < cy + ch {
                // logical coordinates in the card's drawing space (header cut added back)
                return Some((i, (fx - cx) / self.s, (fy - cy) / self.s + c.top_cut));
            }
        }
        None
    }

    fn cursor() -> (i32, i32) {
        let mut p = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut p) };
        (p.x, p.y)
    }

    fn mouse_down(&mut self, x: i32, y: i32) {
        let now = now_f();
        let Some((i, lx, ly)) = self.card_at(x, y) else { return };
        let hit = self.layout.cards[i].hit(lx, ly);
        unsafe { SetCapture(self.hwnd) };
        if let Some(Action::Slider(k)) = hit {
            self.layout.cards[i].slider_begin(k, lx);
        }
        let _ = now;
        self.press = Some(Press { cursor: Self::cursor(), win: (self.win_x, self.win_y), card: i, hit, moved: false });
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        let now = now_f();
        // hover
        let at = self.card_at(x, y);
        let idx = at.map(|a| a.0);
        if idx != self.hover_card {
            if let Some(old) = self.hover_card {
                if let Some(c) = self.layout.cards.get_mut(old) {
                    c.hover(None, now);
                }
            }
            self.hover_card = idx;
            unsafe {
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut tme);
            }
        }
        if let Some((i, lx, ly)) = at {
            self.layout.cards[i].hover(Some((lx, ly)), now);
        }
        let Some(p) = &mut self.press else { return };
        let cur = Self::cursor();
        let (dx, dy) = (cur.0 - p.cursor.0, cur.1 - p.cursor.1);
        if dx.abs() + dy.abs() > 3 {
            p.moved = true;
        }
        if let Some(Action::Slider(k)) = p.hit {
            let (i, hitk) = (p.card, k);
            let c = &self.layout.cards[i];
            let (cx, _) = ((c.x * self.s).round(), 0.0);
            let lx = (x as f32 - cx) / self.s;
            self.layout.cards[i].slider_set(hitk, lx);
            self.layout.cards[i].dirty = true;
            return;
        }
        if p.moved && now - self.last_move >= 0.016 {
            self.last_move = now;
            let (nx, ny) = (p.win.0 + dx, p.win.1 + dy);
            self.win_x = nx;
            self.win_y = ny;
            unsafe { SetWindowPos(self.hwnd, std::ptr::null_mut(), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        }
    }

    fn mouse_up(&mut self) {
        let now = now_f();
        unsafe { ReleaseCapture() };
        let Some(p) = self.press.take() else { return };
        match p.hit {
            Some(Action::Slider(_)) => self.layout.cards[p.card].slider_end(),
            Some(a) if !p.moved => self.layout.cards[p.card].perform(a, now),
            _ => {
                if p.moved {
                    // re-frost every card for its new spot and remember where the dashboard sits
                    self.rebuild_glass();
                    self.full = true;
                    cfg::set("position", serde_json::json!({"x": self.win_x, "y": self.win_y}));
                }
            }
        }
    }

    fn mouse_leave(&mut self) {
        if let Some(old) = self.hover_card.take() {
            if let Some(c) = self.layout.cards.get_mut(old) {
                c.hover(None, now_f());
            }
        }
    }
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn install(app: App) {
    APP.with(|a| *a.borrow_mut() = Some(app));
}

pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.borrow_mut().as_mut().map(f))
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let (x, y) = ((lparam & 0xffff) as i16 as i32, ((lparam >> 16) & 0xffff) as i16 as i32);
    match msg {
        WM_TIMER => {
            let _ = APP.try_with(|a| {
                if let Ok(mut a) = a.try_borrow_mut() {
                    if let Some(app) = a.as_mut() {
                        app.on_timer();
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            with_app(|a| a.mouse_down(x, y));
            0
        }
        WM_MOUSEMOVE => {
            with_app(|a| a.mouse_move(x, y));
            0
        }
        WM_LBUTTONUP => {
            with_app(|a| a.mouse_up());
            0
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.mouse_leave());
            0
        }
        WM_RBUTTONUP | WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        WM_MOUSEACTIVATE => 3, // MA_NOACTIVATE: clicking a card never steals focus
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_loop() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}



#[cfg(test)]
mod tests {
    use super::*;

    fn setup() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            // a copy of the fixture: loading rewrites the config file, and the repo's copy must stay as it is
            let dir = std::env::temp_dir().join(format!("clock_widget-test-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixture/widget_config.json"), dir.join("widget_config.json")).unwrap();
            std::env::set_var("CLOCK_HOME", &dir);
            cfg::load();
        });
    }

    /// The layout must land exactly where the Python widget put its windows (measured on screen).
    #[test]
    fn layout_matches_the_python_widget() {
        setup();
        let l = build(1.0, 1920.0, 1080.0);
        assert_eq!((l.w, l.h), (924.0, 1017.0));
        assert_eq!(l.cards.len(), 21);
        let at = |kind: CardKind, x: f32| l.cards.iter().find(|c| c.kind == kind && c.x == x).unwrap_or_else(|| panic!("{kind:?} at x={x}"));
        let sun = at(CardKind::Sun, 0.0);
        assert_eq!((sun.y, sun.w, sun.h), (535.0, 458.0, 52.0));
        let sites = at(CardKind::Sites, 0.0);
        assert_eq!((sites.y, sites.h), (721.0, 144.0));
        let bots = at(CardKind::Bots, 0.0);
        assert_eq!((bots.y, bots.h), (873.0, 144.0));
        let procs = at(CardKind::Process, 466.0);
        assert_eq!((procs.y, procs.w, procs.h), (846.0, 458.0, 170.0));
        let music = at(CardKind::Music, 466.0);
        assert_eq!((music.w, music.h), (225.0, 142.0));
    }

    #[test]
    fn config_merge_and_strings() {
        let a = serde_json::json!({"a": {"x": 1, "y": 2}, "l": [1, 2]});
        let b = serde_json::json!({"a": {"y": 9}, "l": [3]});
        assert_eq!(cfg::merge(&a, &b), serde_json::json!({"a": {"x": 1, "y": 9}, "l": [3]}));
        assert_eq!(cfg::fmt("H {0:.0f}\u{b0} {1}", &["29".into(), "x".into()]), "H 29\u{b0} x");
    }
}
