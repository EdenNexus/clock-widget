#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Glass desktop dashboard: clocks, calendar, weather, verse of the day, quick launch, system cards.
//! Rust port of clock.py. Setup lives in widget_config.json next to the program.
//!
//!   clock_widget.exe                      run the dashboard
//!   clock_widget.exe --snapshot out.png   draw one frame to a PNG (after a few seconds of data) and exit
mod cards;
mod config;
mod core;
mod gfx;
mod ui;

use windows_sys::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, LOGPIXELSX};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SetProcessDPIAware};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    unsafe { SetProcessDPIAware() };
    config::load();
    // a windowed program has no console: keep any crash in error.log next to the program
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config::file("error.log")) {
            let _ = writeln!(f, "[{}] {info}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
        }
    }));

    let snapshot = args.iter().position(|a| a == "--snapshot").and_then(|i| args.get(i + 1)).cloned();
    if snapshot.is_none() && !args.iter().any(|a| a == "--bench") && already_running() {
        return;
    }
    let (sw, sh) = unsafe { (GetSystemMetrics(0) as u32, GetSystemMetrics(1) as u32) };
    let dpi = unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let d = GetDeviceCaps(dc, LOGPIXELSX as i32);
        ReleaseDC(std::ptr::null_mut(), dc);
        if d > 0 { d as f32 / 96.0 } else { 1.0 }
    };
    core::start_workers(&|k| ui::is_on(k));
    let mut app = ui::App::new(sw, sh, dpi);

    if let Some(path) = snapshot {
        let secs: f64 = args.iter().position(|a| a == "--wait").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(8.0);
        std::thread::sleep(std::time::Duration::from_secs_f64(secs));
        app.render();
        save_png(&app, &path);
        return;
    }
    if args.iter().any(|a| a == "--bench") {
        std::thread::sleep(std::time::Duration::from_secs(5));
        app.render();
        let t0 = std::time::Instant::now();
        for _ in 0..50 {
            app.render();
        }
        let per = t0.elapsed().as_secs_f64() * 1000.0 / 50.0;
        let _ = std::fs::write(config::file("bench.txt"), format!("render {per:.2} ms/frame\n"));
        return;
    }
    app.create_window();
    ui::install(app);
    ui::run_loop();
}

fn already_running() -> bool {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = "Local\\RustClockDashboard\0".encode_utf16().collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        let _ = h; // held for the life of the process
        GetLastError() == 183 // ERROR_ALREADY_EXISTS
    }
}

/// Save the frame over the blurred wallpaper so the glass can be judged by eye.
fn save_png(app: &ui::App, path: &str) {
    let (w, h) = (app.pw, app.ph);
    let mut img = image::RgbaImage::new(w, h);
    let data = app.frame.data();
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let (a, back) = (data[i + 3] as u32, app.wall.as_ref().map(|wl| {
                let px = (app.win_x + x as i32).clamp(0, wl.w as i32 - 1) as usize;
                let py = (app.win_y + y as i32).clamp(0, wl.h as i32 - 1) as usize;
                let j = (py * wl.w as usize + px) * 3;
                [wl.rgb[j] as u32, wl.rgb[j + 1] as u32, wl.rgb[j + 2] as u32]
            }).unwrap_or([40, 20, 70]));
            let mix = |c: usize| (data[i + c] as u32 + back[c] * (255 - a) / 255).min(255) as u8;
            img.put_pixel(x, y, image::Rgba([mix(0), mix(1), mix(2), 255]));
        }
    }
    let _ = img.save(path);
}



