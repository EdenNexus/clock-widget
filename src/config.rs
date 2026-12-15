//! The setup file: widget_config.json next to the program. Edit it and restart.
//! Missing keys fall back to default_config.json (built in). Dragging the dashboard saves its
//! position here, and the verse language and weather location are saved here too.
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

pub const DEFAULT_JSON: &str = include_str!("default_config.json");

static HOME: OnceLock<PathBuf> = OnceLock::new();
static CFG: OnceLock<Mutex<Value>> = OnceLock::new();

/// The folder holding widget_config.json, screentime.json, the caches and the .ps1 helpers.
pub fn home() -> PathBuf {
    HOME.get_or_init(|| {
        if let Ok(p) = std::env::var("CLOCK_HOME") {
            return PathBuf::from(p);
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.join("widget_config.json").exists() {
                    return dir.to_path_buf();
                }
            }
        }
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    })
    .clone()
}

pub fn file(name: &str) -> PathBuf {
    home().join(name)
}

/// Overlay `over` on `base`: objects merge key by key, everything else (lists too) is replaced.
pub fn merge(base: &Value, over: &Value) -> Value {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            let mut out = b.clone();
            for (k, v) in o {
                let merged = match b.get(k) {
                    Some(bv) => merge(bv, v),
                    None => v.clone(),
                };
                out.insert(k.clone(), merged);
            }
            Value::Object(out)
        }
        _ => over.clone(),
    }
}

pub fn load() {
    let defaults: Value = serde_json::from_str(DEFAULT_JSON).expect("default_config.json");
    let path = file("widget_config.json");
    let mut cfg = defaults.clone();
    let mut rewrite = !path.exists();
    if path.exists() {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let text = text.trim_start_matches('\u{feff}');
        match serde_json::from_str::<Value>(text) {
            Ok(user) => {
                cfg = merge(&defaults, &user);
                rewrite = cfg != user; // new options since the file was written: rewrite it
            }
            Err(_) => {
                let _ = std::fs::rename(&path, file("widget_config.json.bad"));
                rewrite = true;
            }
        }
    }
    let _ = CFG.set(Mutex::new(cfg));
    if rewrite {
        save();
    }
}

pub fn save() {
    let Some(m) = CFG.get() else { return };
    let text = serde_json::to_string_pretty(&*m.lock().unwrap()).unwrap_or_default();
    let tmp = file("widget_config.json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, file("widget_config.json"));
    }
}

/// Read a dotted path such as "look.scale".
pub fn get(path: &str) -> Value {
    let m = CFG.get().expect("config not loaded").lock().unwrap();
    let mut cur = &*m;
    for part in path.split('.') {
        match cur.get(part) {
            Some(v) => cur = v,
            None => return Value::Null,
        }
    }
    cur.clone()
}

/// Set a dotted path (creating objects on the way).
pub fn set(path: &str, value: Value) {
    let Some(m) = CFG.get() else { return };
    {
        let mut root = m.lock().unwrap();
        let mut cur = &mut *root;
        let parts: Vec<&str> = path.split('.').collect();
        for (i, part) in parts.iter().enumerate() {
            if i + 1 == parts.len() {
                if let Value::Object(map) = cur {
                    map.insert(part.to_string(), value);
                }
                break;
            }
            if let Value::Object(map) = cur {
                cur = map.entry(part.to_string()).or_insert_with(|| Value::Object(Default::default()));
            } else {
                break;
            }
        }
    }
    save();
}

pub fn f(path: &str, default: f64) -> f64 {
    get(path).as_f64().unwrap_or(default)
}

pub fn i(path: &str, default: i64) -> i64 {
    get(path).as_i64().unwrap_or(default)
}

pub fn b(path: &str, default: bool) -> bool {
    get(path).as_bool().unwrap_or(default)
}

pub fn s(path: &str, default: &str) -> String {
    get(path).as_str().map(|x| x.to_string()).unwrap_or_else(|| default.to_string())
}

pub fn arr(path: &str) -> Vec<Value> {
    get(path).as_array().cloned().unwrap_or_default()
}

/// "#rrggbb" -> [r, g, b, 255]
pub fn hex(s: &str) -> [u8; 4] {
    let t = s.trim_start_matches('#');
    let v = u32::from_str_radix(t, 16).unwrap_or(0xffffff);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]
}

pub fn color(path: &str, default: &str) -> [u8; 4] {
    hex(&s(path, default))
}

/// Visible text by key from widget_strings.json (the key itself if missing).
pub fn t(key: &str) -> String {
    static STRINGS: OnceLock<Value> = OnceLock::new();
    let v = STRINGS.get_or_init(|| {
        std::fs::read_to_string(file("widget_strings.json"))
            .ok()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or(Value::Null)
    });
    v.get(key).and_then(|x| x.as_str()).unwrap_or(key).to_string()
}

/// Python-style "{0:.0f}" / "{1}" substitution for the strings file.
pub fn fmt(template: &str, args: &[String]) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '{' {
            out.push(c);
            continue;
        }
        let mut spec = String::new();
        for d in chars.by_ref() {
            if d == '}' {
                break;
            }
            spec.push(d);
        }
        let idx: usize = spec.split(':').next().unwrap_or("0").parse().unwrap_or(0);
        out.push_str(args.get(idx).map(|s| s.as_str()).unwrap_or(""));
    }
    out
}
