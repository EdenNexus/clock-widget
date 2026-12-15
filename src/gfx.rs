//! Drawing: shapes (tiny-skia), text with real shaping (cosmic-text, so Malayalam works), and the
//! frosted-glass look made from your blurred wallpaper.
use crate::config as cfg;
use cosmic_text::{Align, Attrs, Buffer, Color as CColor, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight, Wrap};
use std::collections::HashMap;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform};

pub type Rgba = [u8; 4];

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

pub fn lerp_color(c1: Rgba, c2: Rgba, t: f32) -> Rgba {
    let m = |a: u8, b: u8| lerp(a as f32, b as f32, t).round().clamp(0.0, 255.0) as u8;
    [m(c1[0], c2[0]), m(c1[1], c2[1]), m(c1[2], c2[2]), 255]
}

// ---------------------------------------------------------------- fonts
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Base,
    Semi,
    Light,
    Bold,
    Serif,
    SerifItalic,
    Ml,
    MlBold,
}

#[derive(Clone, Copy)]
pub struct Font {
    pub kind: Kind,
    pub pt: f32,
}

pub fn base(pt: f32) -> Font {
    Font { kind: Kind::Base, pt }
}
pub fn semi(pt: f32) -> Font {
    Font { kind: Kind::Semi, pt }
}
pub fn light(pt: f32) -> Font {
    Font { kind: Kind::Light, pt }
}
pub fn bold(pt: f32) -> Font {
    Font { kind: Kind::Bold, pt }
}
pub fn serif_italic(pt: f32) -> Font {
    Font { kind: Kind::SerifItalic, pt }
}
pub fn ml(pt: f32) -> Font {
    Font { kind: Kind::Ml, pt }
}
pub fn ml_bold(pt: f32) -> Font {
    Font { kind: Kind::MlBold, pt }
}

/// "Segoe UI Semibold" -> ("Segoe UI", 600): the weights live inside one family in the font database.
fn split_family(name: &str) -> (String, Weight) {
    for (suffix, w) in [(" Semibold", 600), (" Light", 300), (" Bold", 700)] {
        if let Some(b) = name.strip_suffix(suffix) {
            return (b.to_string(), Weight(w));
        }
    }
    (name.to_string(), Weight(400))
}

#[derive(Hash, PartialEq, Eq)]
struct Key {
    text: String,
    kind: Kind,
    px: u32,
    wrap: u32,
    center: bool,
}

pub struct Fonts {
    pub fs: FontSystem,
    swash: SwashCache,
    cache: HashMap<Key, Buffer>,
    names: HashMap<Kind, (String, Weight, bool)>,
}

impl Fonts {
    pub fn new() -> Self {
        let n = |k: &str, d: &str| cfg::s(&format!("theme.{k}"), d);
        let mut names = HashMap::new();
        let (fam, w) = split_family(&n("font", "Segoe UI"));
        names.insert(Kind::Base, (fam, w, false));
        let (fam, w) = split_family(&n("font_semibold", "Segoe UI Semibold"));
        names.insert(Kind::Semi, (fam, w, false));
        let (fam, w) = split_family(&n("font_light", "Segoe UI Light"));
        names.insert(Kind::Light, (fam, w, false));
        let (fam, w) = split_family(&n("font_bold", "Segoe UI Bold"));
        names.insert(Kind::Bold, (fam, w, false));
        let (fam, _) = split_family(&n("font_serif", "Georgia"));
        names.insert(Kind::Serif, (fam.clone(), Weight(400), false));
        names.insert(Kind::SerifItalic, (fam, Weight(400), true));
        let (fam, _) = split_family(&n("font_malayalam", "Nirmala UI"));
        names.insert(Kind::Ml, (fam.clone(), Weight(400), false));
        names.insert(Kind::MlBold, (fam, Weight(700), false));
        Fonts { fs: FontSystem::new(), swash: SwashCache::new(), cache: HashMap::new(), names }
    }

    fn build(&mut self, text: &str, kind: Kind, px: f32, wrap: Option<f32>, center: bool) -> Buffer {
        let (fam, weight, italic) = self.names[&kind].clone();
        let lh = (px * 1.33).round().max(px);
        let mut b = Buffer::new(&mut self.fs, Metrics::new(px, lh));
        b.set_size(&mut self.fs, wrap, None);
        b.set_wrap(&mut self.fs, if wrap.is_some() { Wrap::Word } else { Wrap::None });
        let attrs = Attrs::new().family(Family::Name(&fam)).weight(weight).style(if italic { Style::Italic } else { Style::Normal });
        b.set_text(&mut self.fs, text, attrs, Shaping::Advanced);
        if center {
            for l in b.lines.iter_mut() {
                l.set_align(Some(Align::Center));
            }
        }
        b.shape_until_scroll(&mut self.fs, false);
        b
    }

    fn shaped(&mut self, text: &str, kind: Kind, px: f32, wrap: Option<f32>, center: bool) -> &Buffer {
        if self.cache.len() > 3000 {
            self.cache.clear();
        }
        let key = Key { text: text.to_string(), kind, px: (px * 10.0) as u32, wrap: wrap.map(|w| (w * 10.0) as u32).unwrap_or(0), center };
        if !self.cache.contains_key(&key) {
            let b = self.build(text, kind, px, wrap, center);
            self.cache.insert(Key { text: text.to_string(), kind, px: (px * 10.0) as u32, wrap: wrap.map(|w| (w * 10.0) as u32).unwrap_or(0), center }, b);
        }
        self.cache.get(&key).unwrap()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Anchor {
    Center,
    W,
    E,
}

// ---------------------------------------------------------------- canvas
pub struct Canvas<'a> {
    pub pm: &'a mut Pixmap,
    pub fonts: &'a mut Fonts,
    pub s: f32,      // pixels per logical unit (scale x DPI)
    pub s_cfg: f32,  // the config scale alone (used to size fonts the way the old widget did)
    pub dpi: f32,    // system DPI / 96
    pub ox: f32,     // card top-left in window pixels
    pub oy: f32,
    pub ydelta: f32, // logical px every item is shifted vertically (negative = up)
    pub fast_until: &'a std::cell::Cell<f64>,
}

impl<'a> Canvas<'a> {
    fn tf(&self) -> Transform {
        Transform::from_row(self.s, 0.0, 0.0, self.s, self.ox, self.oy + self.ydelta * self.s)
    }

    /// Ask for fast (30 fps) frames for the next `secs` seconds (glides, hover, flashes).
    pub fn fast(&self, secs: f64) {
        let t = crate::core::now_f() + secs;
        if t > self.fast_until.get() {
            self.fast_until.set(t);
        }
    }

    fn paint(c: Rgba) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color_rgba8(c[0], c[1], c[2], c[3]);
        p.anti_alias = true;
        p
    }

    fn fill(&mut self, path: &Path, c: Rgba) {
        let tf = self.tf();
        self.pm.fill_path(path, &Self::paint(c), FillRule::Winding, tf, None);
    }

    fn stroke(&mut self, path: &Path, c: Rgba, w: f32, round: bool) {
        let tf = self.tf();
        let st = Stroke { width: w, line_cap: if round { LineCap::Round } else { LineCap::Butt }, line_join: LineJoin::Round, ..Default::default() };
        self.pm.stroke_path(path, &Self::paint(c), &st, tf, None);
    }

    pub fn oval(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, fill: Option<Rgba>, outline: Option<(Rgba, f32)>) {
        let Some(r) = Rect::from_ltrb(x0.min(x1), y0.min(y1), x0.max(x1).max(x0.min(x1) + 0.01), y0.max(y1).max(y0.min(y1) + 0.01)) else { return };
        let Some(p) = PathBuilder::from_oval(r) else { return };
        if let Some(c) = fill {
            self.fill(&p, c);
        }
        if let Some((c, w)) = outline {
            self.stroke(&p, c, w, false);
        }
    }

    pub fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, fill: Option<Rgba>, outline: Option<(Rgba, f32)>) {
        let Some(r) = Rect::from_ltrb(x0.min(x1), y0.min(y1), x0.max(x1).max(x0.min(x1) + 0.01), y0.max(y1).max(y0.min(y1) + 0.01)) else { return };
        let p = PathBuilder::from_rect(r);
        if let Some(c) = fill {
            self.fill(&p, c);
        }
        if let Some((c, w)) = outline {
            self.stroke(&p, c, w, false);
        }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgba, w: f32, round: bool) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(p) = pb.finish() {
            self.stroke(&p, c, w, round);
        }
    }

    /// Connected line through the points; `smooth` rounds it like Tk's smooth=True.
    pub fn polyline(&mut self, pts: &[(f32, f32)], c: Rgba, w: f32, smooth: bool) {
        if pts.len() < 2 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        if smooth && pts.len() > 2 {
            let mid = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let m = mid(pts[0], pts[1]);
            pb.line_to(m.0, m.1);
            for i in 1..pts.len() - 1 {
                let m = mid(pts[i], pts[i + 1]);
                pb.quad_to(pts[i].0, pts[i].1, m.0, m.1);
            }
            let l = pts[pts.len() - 1];
            pb.line_to(l.0, l.1);
        } else {
            for p in &pts[1..] {
                pb.line_to(p.0, p.1);
            }
        }
        if let Some(p) = pb.finish() {
            self.stroke(&p, c, w, true);
        }
    }

    pub fn polygon(&mut self, pts: &[(f32, f32)], fill: Rgba) {
        if pts.len() < 3 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for p in &pts[1..] {
            pb.line_to(p.0, p.1);
        }
        pb.close();
        if let Some(p) = pb.finish() {
            self.fill(&p, fill);
        }
    }

    /// Tk-style arc outline: angles in degrees, counter-clockwise from 3 o'clock.
    pub fn arc(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, start: f32, extent: f32, c: Rgba, w: f32) {
        let (cx, cy, rx, ry) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0).abs() / 2.0, (y1 - y0).abs() / 2.0);
        let n = 16;
        let pts: Vec<(f32, f32)> = (0..=n)
            .map(|i| {
                let a = (start + extent * i as f32 / n as f32).to_radians();
                (cx + rx * a.cos(), cy - ry * a.sin())
            })
            .collect();
        self.polyline(&pts, c, w, false);
    }

    // ------------------------------------------------------------ text
    /// Font size in pixels the way the old widget sized it: whole points (min 7) at 96 dpi.
    pub fn font_px(&self, f: Font) -> f32 {
        (f.pt * self.s_cfg).round().max(7.0) * 4.0 / 3.0 * self.dpi
    }

    /// Width of a single line of text in logical units.
    pub fn text_width(&mut self, s: &str, f: Font) -> f32 {
        let px = self.font_px(f);
        let b = self.fonts.shaped(s, f.kind, px, None, false);
        b.layout_runs().map(|r| r.line_w).fold(0.0, f32::max) / self.s
    }

    /// Draw one line of text; returns its box (x0, y0, x1, y1) in logical units.
    pub fn text(&mut self, x: f32, y: f32, s: &str, f: Font, c: Rgba, anchor: Anchor) -> (f32, f32, f32, f32) {
        if s.is_empty() {
            return (x, y, x, y);
        }
        let px = self.font_px(f);
        let (ox, oy, sc, yd) = (self.ox, self.oy, self.s, self.ydelta);
        let Fonts { fs, swash, .. } = &mut *self.fonts;
        let _ = (&fs, &swash);
        let b = self.fonts.shaped(s, f.kind, px, None, false);
        let w = b.layout_runs().map(|r| r.line_w).fold(0.0, f32::max);
        let lh = b.layout_runs().next().map(|r| r.line_height).unwrap_or(px * 1.33);
        let dx = ox + x * sc - match anchor {
            Anchor::Center => w / 2.0,
            Anchor::W => 0.0,
            Anchor::E => w,
        };
        let dy = oy + (y + yd) * sc - lh / 2.0;
        self.blit_text(s, f, px, None, false, dx.round() as i32, dy.round() as i32, c);
        ((dx - ox) / sc, (dy - oy) / sc - yd, (dx - ox + w) / sc, (dy - oy + lh) / sc - yd)
    }

    /// Centred text wrapped to `width` logical units, its box centred on (x, y). Returns (x0, y0, x1, y1).
    pub fn text_wrapped(&mut self, x: f32, y: f32, s: &str, f: Font, c: Rgba, width: f32, draw: bool) -> (f32, f32, f32, f32) {
        let px = self.font_px(f);
        let wpx = width * self.s;
        let b = self.fonts.shaped(s, f.kind, px, Some(wpx), true);
        let lines = b.layout_runs().count().max(1) as f32;
        let lh = b.layout_runs().next().map(|r| r.line_height).unwrap_or(px * 1.33);
        let h = lines * lh;
        let dx = self.ox + x * self.s - wpx / 2.0;
        let dy = self.oy + (y + self.ydelta) * self.s - h / 2.0;
        if draw {
            self.blit_text(s, f, px, Some(wpx), true, dx.round() as i32, dy.round() as i32, c);
        }
        let (ox, oy, sc, yd) = (self.ox, self.oy, self.s, self.ydelta);
        ((dx - ox) / sc, (dy - oy) / sc - yd, (dx - ox + wpx) / sc, (dy - oy + h) / sc - yd)
    }

    fn blit_text(&mut self, s: &str, f: Font, px: f32, wrap: Option<f32>, center: bool, dx: i32, dy: i32, c: Rgba) {
        let _ = self.fonts.shaped(s, f.kind, px, wrap, center);
        let key = Key { text: s.to_string(), kind: f.kind, px: (px * 10.0) as u32, wrap: wrap.map(|w| (w * 10.0) as u32).unwrap_or(0), center };
        let Fonts { fs, swash, cache, .. } = &mut *self.fonts;
        let Some(buf) = cache.get(&key) else { return };
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let data = self.pm.data_mut();
        buf.draw(fs, swash, CColor::rgba(c[0], c[1], c[2], c[3]), |gx, gy, gw, gh, col| {
            let a = col.a() as u32;
            if a == 0 {
                return;
            }
            let (x0, y0) = (dx + gx, dy + gy);
            for yy in y0.max(0)..(y0 + gh as i32).min(ph) {
                for xx in x0.max(0)..(x0 + gw as i32).min(pw) {
                    let i = ((yy * pw + xx) * 4) as usize;
                    let inv = 255 - a;
                    data[i] = ((col.r() as u32 * a + data[i] as u32 * inv) / 255) as u8;
                    data[i + 1] = ((col.g() as u32 * a + data[i + 1] as u32 * inv) / 255) as u8;
                    data[i + 2] = ((col.b() as u32 * a + data[i + 2] as u32 * inv) / 255) as u8;
                    data[i + 3] = (a + data[i + 3] as u32 * inv / 255).min(255) as u8;
                }
            }
        });
    }
}

// ---------------------------------------------------------------- wallpaper + glass
pub struct Wall {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u8>, // already blurred
}

fn boxes_for_gauss(sigma: f32, n: usize) -> Vec<usize> {
    let w_ideal = (12.0 * sigma * sigma / n as f32 + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma - (n as f32) * (wl * wl) as f32 - 4.0 * n as f32 * wl as f32 - 3.0 * n as f32) / (-4.0 * wl as f32 - 4.0);
    let m = m_ideal.round() as usize;
    (0..n).map(|i| if i < m { wl.max(1) as usize } else { wu.max(1) as usize }).collect()
}

fn box_blur_pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (outer, inner, stride_in, stride_out) = if horizontal { (h, w, 3, 3) } else { (w, h, w * 3, w * 3) };
    let line_step = if horizontal { w * 3 } else { 3 };
    let norm = (2 * r + 1) as i32;
    for o in 0..outer {
        let base = o * line_step;
        for ch in 0..3 {
            let at = |i: i64| -> i32 {
                let i = i.clamp(0, inner as i64 - 1) as usize;
                src[base + i * stride_in + ch] as i32
            };
            let mut acc: i32 = 0;
            for k in -(r as i64)..=(r as i64) {
                acc += at(k);
            }
            for i in 0..inner {
                dst[base + i * stride_out + ch] = (acc / norm) as u8;
                acc += at(i as i64 + r as i64 + 1) - at(i as i64 - r as i64);
            }
        }
    }
}

pub fn blur_rgb(rgb: &mut Vec<u8>, w: usize, h: usize, sigma: f32) {
    let mut tmp = vec![0u8; rgb.len()];
    for size in boxes_for_gauss(sigma.max(0.5), 3) {
        let r = (size - 1) / 2;
        box_blur_pass(rgb, &mut tmp, w, h, r, true);
        box_blur_pass(&tmp, rgb, w, h, r, false);
    }
}

fn wallpaper_paths() -> Vec<String> {
    let mut v = vec![format!(r"{}\Microsoft\Windows\Themes\TranscodedWallpaper", std::env::var("APPDATA").unwrap_or_default())];
    if let Some(p) = registry_wallpaper() {
        v.push(p);
    }
    v
}

fn registry_wallpaper() -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let sub: Vec<u16> = "Control Panel\\Desktop\0".encode_utf16().collect();
    let name: Vec<u16> = "WallPaper\0".encode_utf16().collect();
    let mut buf = [0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, sub.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut len) };
    if r != 0 {
        return None;
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// Your wallpaper fitted to the screen and blurred. None if it cannot be read (cards fall back to flat tint).
pub fn load_wall(sw: u32, sh: u32, sigma: f32) -> Option<Wall> {
    for p in wallpaper_paths() {
        let Ok(rd) = image::ImageReader::open(&p) else { continue };
        let Ok(rd) = rd.with_guessed_format() else { continue };
        let Ok(img) = rd.decode() else { continue };
        let img = img.to_rgb8();
        let (iw, ih) = img.dimensions();
        let k = (sw as f32 / iw as f32).max(sh as f32 / ih as f32);
        let (nw, nh) = (((iw as f32 * k).ceil() as u32).max(sw), ((ih as f32 * k).ceil() as u32).max(sh));
        let resized = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
        let (cx, cy) = ((nw - sw) / 2, (nh - sh) / 2);
        let cropped = image::imageops::crop_imm(&resized, cx, cy, sw, sh).to_image();
        let mut rgb = cropped.into_raw();
        blur_rgb(&mut rgb, sw as usize, sh as usize, sigma);
        return Some(Wall { w: sw, h: sh, rgb });
    }
    None
}

#[derive(Clone, Copy)]
pub struct GlassStyle {
    pub radius: f32,
    pub darken: f32,
    pub frost: f32,
    pub sheen: f32,
    pub edge: u8,
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = r * 0.552_284_75;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// One frosted-glass pane of w x h pixels sitting at screen position (sx, sy): the blurred wallpaper
/// behind it, tinted and given a milky veil, a diagonal sheen and a bright edge, with smooth rounded corners.
pub fn make_glass(wall: Option<&Wall>, w: u32, h: u32, sx: i32, sy: i32, st: &GlassStyle, tint: [u8; 3], s: f32) -> Pixmap {
    let mut pm = Pixmap::new(w.max(1), h.max(1)).unwrap();
    let radius = (st.radius * s).round().max(3.0);
    {
        let data = pm.data_mut();
        let (wf, hf) = ((w.max(2) - 1) as f32, (h.max(2) - 1) as f32);
        for y in 0..h {
            let gv = 1.0 - y as f32 / hf; // 1 at the top
            for x in 0..w {
                let (mut r, mut g, mut b) = match wall {
                    Some(wl) => {
                        let px = (sx + x as i32).clamp(0, wl.w as i32 - 1) as usize;
                        let py = (sy + y as i32).clamp(0, wl.h as i32 - 1) as usize;
                        let i = (py * wl.w as usize + px) * 3;
                        (wl.rgb[i] as f32, wl.rgb[i + 1] as f32, wl.rgb[i + 2] as f32)
                    }
                    None => (70.0, 90.0, 110.0),
                };
                r = r * (1.0 - st.darken) + tint[0] as f32 * st.darken;
                g = g * (1.0 - st.darken) + tint[1] as f32 * st.darken;
                b = b * (1.0 - st.darken) + tint[2] as f32 * st.darken;
                let gh = 1.0 - x as f32 / wf; // 1 at the left
                let veil = (st.frost + st.sheen * (gv + gh) / 2.0 - st.frost * st.sheen * (gv + gh) / 2.0).clamp(0.0, 1.0);
                r += (255.0 - r) * veil;
                g += (255.0 - g) * veil;
                b += (255.0 - b) * veil;
                let i = ((y * w + x) * 4) as usize;
                data[i] = r.round().clamp(0.0, 255.0) as u8;
                data[i + 1] = g.round().clamp(0.0, 255.0) as u8;
                data[i + 2] = b.round().clamp(0.0, 255.0) as u8;
                data[i + 3] = 255;
            }
        }
    }
    if st.edge > 0 {
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.set_color_rgba8(255, 255, 255, st.edge);
        let ow = (2.0 * s).round().max(1.0);
        if let Some(p) = rounded_rect_path(1.0, 1.0, w as f32 - 2.0, h as f32 - 2.0, radius) {
            pm.stroke_path(&p, &paint, &Stroke { width: ow, ..Default::default() }, Transform::identity(), None);
        }
        let ins = (4.0 * s).round().max(2.0);
        paint.set_color_rgba8(255, 255, 255, st.edge / 4);
        if let Some(p) = rounded_rect_path(ins, ins, w as f32 - 2.0 * ins, h as f32 - 2.0 * ins, (radius - ins + 1.0).max(1.0)) {
            pm.stroke_path(&p, &paint, &Stroke { width: 1.0, ..Default::default() }, Transform::identity(), None);
        }
    }
    // smooth rounded corners: multiply by an anti-aliased mask (premultiplied)
    let mut mask = Pixmap::new(w.max(1), h.max(1)).unwrap();
    let mut mp = Paint::default();
    mp.anti_alias = true;
    mp.set_color_rgba8(255, 255, 255, 255);
    if let Some(p) = rounded_rect_path(0.0, 0.0, w as f32, h as f32, radius) {
        mask.fill_path(&p, &mp, FillRule::Winding, Transform::identity(), None);
    }
    let md = mask.data();
    let data = pm.data_mut();
    for i in (0..data.len()).step_by(4) {
        let a = md[i + 3] as u32;
        if a == 255 {
            continue;
        }
        data[i] = (data[i] as u32 * a / 255) as u8;
        data[i + 1] = (data[i + 1] as u32 * a / 255) as u8;
        data[i + 2] = (data[i + 2] as u32 * a / 255) as u8;
        data[i + 3] = a as u8;
    }
    pm
}
