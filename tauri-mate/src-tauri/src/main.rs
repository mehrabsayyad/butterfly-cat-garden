use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_single_instance::init as single_instance_init;

struct State {
    collection: Arc<Mutex<Option<Value>>>,
    paused: Arc<Mutex<bool>>,
    visible: Arc<Mutex<bool>>,
}

fn get_state(app: &AppHandle) -> State {
    let s = app.state::<State>();
    State {
        collection: Arc::clone(&s.collection),
        paused: Arc::clone(&s.paused),
        visible: Arc::clone(&s.visible),
    }
}

fn lock_bool(m: &Arc<Mutex<bool>>, fallback: bool) -> bool {
    match m.lock() {
        Ok(g) => *g,
        Err(_) => fallback,
    }
}

fn set_bool(m: &Arc<Mutex<bool>>, v: bool) {
    if let Ok(mut g) = m.lock() {
        *g = v;
    }
}

fn data_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok()
}

fn candidate_paths(app: &AppHandle) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            v.push(dir.join("garden-collection.json"));
        }
    }
    if let Some(dir) = data_dir(app) {
        v.push(dir.join("collection.json"));
    }
    if let Ok(doc) = app.path().document_dir() {
        v.push(doc.join("ButterflyGarden").join("garden-collection.json"));
    }
    v
}

fn read_collection(app: &AppHandle) -> Option<Value> {
    for p in candidate_paths(app) {
        if let Ok(text) = fs::read_to_string(&p) {
            if let Ok(data) = serde_json::from_str::<Value>(&text) {
                if data.get("species").and_then(|s| s.as_array()).is_some() {
                    return Some(data);
                }
            }
        }
    }
    None
}

fn save_collection(app: &AppHandle, data: &Value) -> bool {
    if let Some(dir) = data_dir(app) {
        let _ = fs::create_dir_all(&dir);
        let p = dir.join("collection.json");
        if fs::write(&p, serde_json::to_string_pretty(data).unwrap_or_default()).is_ok() {
            return true;
        }
    }
    false
}

fn emit_collection(app: &AppHandle, data: Option<&Value>) {
    if let Some(w) = app.get_webview_window("main") {
        let payload = match data {
            Some(d) => d.clone(),
            None => json!({"species": []}),
        };
        let _ = w.emit("mate:collection", payload);
    }
}

fn set_visible(app: &AppHandle, visible: bool) {
    let st = get_state(app);
    set_bool(&st.visible, visible);
    if let Some(w) = app.get_webview_window("main") {
        if visible {
            let _ = w.show();
        } else {
            let _ = w.hide();
        }
    }
}

fn set_paused(app: &AppHandle, paused: bool) {
    let st = get_state(app);
    set_bool(&st.paused, paused);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.emit("mate:command", json!({"action": "pause", "value": paused}));
    }
}

fn import_collection(app: &AppHandle) {
    let picked = rfd::FileDialog::new()
        .add_filter("Garden collection", &["json"])
        .pick_file();
    if let Some(path) = picked {
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(data) = serde_json::from_str::<Value>(&text) {
                if data.get("species").and_then(|s| s.as_array()).is_some() {
                    save_collection(app, &data);
                    {
                        let st = get_state(app);
                        if let Ok(mut g) = st.collection.lock() {
                            *g = Some(data.clone());
                        }
                    }
                    emit_collection(app, Some(&data));
                    return;
                }
            }
        }
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Butterfly Garden Mate")
            .set_description("این فایل کالکشن معتبر نیست. فایل garden-collection.json دانلودشده از باغ را انتخاب کن.")
            .show();
    }
}

fn show_about(app: &AppHandle) {
    let n = {
        let st = get_state(app);
        match st.collection.lock() {
            Ok(g) => g
                .as_ref()
                .and_then(|d| d.get("species"))
                .and_then(|s| s.as_array())
                .map(|a| a.len())
                .unwrap_or(0),
            Err(_) => 0,
        }
    };
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Info)
        .set_title("Butterfly Garden Mate")
        .set_description(format!(
            "گونه‌های موجود در کالکشن: {}\n\nروی پروانه کلیک کن تا فرار کنه؛ بقیه‌ی کلیک‌ها به برنامه‌های زیر می‌رسن.\nبرای خروج از آیکون سینی کنار ساعت ویندوز، گزینه‌ی خروج را بزن.",
            n
        ))
        .show();
}

#[tauri::command]
fn get_init(app: AppHandle) -> Value {
    let collection = read_collection(&app);
    {
        let st = get_state(&app);
        if let Ok(mut g) = st.collection.lock() {
            *g = collection.clone();
        }
    }
    json!({
        "collection": collection.unwrap_or_else(|| json!({"species": []}))
    })
}

fn make_tray_image() -> Image<'static> {
    // 32x32 RGBA butterfly drawn at runtime (no icon files needed).
    let s: i32 = 32;
    let mut px = vec![0u8; (s * s * 4) as usize];
    let wing = |x: i32, y: i32, cx: f32, cy: f32, rx: f32, ry: f32| -> bool {
        let dx = (x as f32 - cx) / rx;
        let dy = (y as f32 - cy) / ry;
        dx * dx + dy * dy < 1.0
    };
    for y in 0..s {
        for x in 0..s {
            let o = ((y * s + x) * 4) as usize;
            let mut col: Option<(u8, u8, u8)> = None;
            if wing(x, y, 9.0, 13.0, 8.0, 7.0)
                || wing(x, y, 10.0, 21.0, 7.0, 5.5)
                || wing(x, y, 23.0, 13.0, 8.0, 7.0)
                || wing(x, y, 22.0, 21.0, 7.0, 5.5)
            {
                col = Some((246, 140, 60));
            }
            if (x - 16).abs() <= 1 && y >= 7 && y <= 26 {
                col = Some((40, 32, 44));
            }
            if (((x - 16).pow(2) + (y - 6).pow(2)) as f32).sqrt() < 2.2 {
                col = Some((40, 32, 44));
            }
            if let Some((r, g, b)) = col {
                px[o] = r;
                px[o + 1] = g;
                px[o + 2] = b;
                px[o + 3] = 255;
            }
        }
    }
    Image::new_owned(px, s as u32, s as u32)
}

fn main() {
    tauri::Builder::default()
        .plugin(single_instance_init(|app, _args, _cwd| {
            set_visible(app, true);
        }))
        .manage(State {
            collection: Arc::new(Mutex::new(None)),
            paused: Arc::new(Mutex::new(false)),
            visible: Arc::new(Mutex::new(true)),
        })
        .invoke_handler(tauri::generate_handler![get_init])
        .setup(|app| {
            let handle = app.handle().clone();

            // Fullscreen transparent overlay on the primary monitor.
            if let Some(w) = handle.get_webview_window("main") {
                if let Ok(mon) = handle.primary_monitor() {
                    if let Some(m) = mon {
                        let s = m.size();
                        let pos = m.position();
                        let _ = w.set_position(tauri::PhysicalPosition::new(pos.x, pos.y));
                        let _ = w.set_size(tauri::PhysicalSize::new(s.width, s.height));
                    }
                }
                let _ = w.set_ignore_cursor_events(true);
                let _ = w.show();
            }

            // Native tray (Tauri-managed; no manual icon lifetime issues).
            let show_i = MenuItem::with_id(&handle, "show", "نمایش پروانه‌ها", true, None::<&str>)?;
            let hide_i = MenuItem::with_id(&handle, "hide", "پنهان کردن", true, None::<&str>)?;
            let pause_i = MenuItem::with_id(&handle, "pause", "مکث", true, None::<&str>)?;
            let spawn_i = MenuItem::with_id(&handle, "spawn", "یه پروانه‌ی تازه بیار", true, None::<&str>)?;
            let import_i = MenuItem::with_id(&handle, "import", "وارد کردن فایل کالکشن باغ…", true, None::<&str>)?;
            let about_i = MenuItem::with_id(&handle, "about", "درباره", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(&handle, "quit", "خروج", true, None::<&str>)?;
            let menu = Menu::with_items(
                &handle,
                &[
                    &show_i,
                    &hide_i,
                    &pause_i,
                    &spawn_i,
                    &import_i,
                    &about_i,
                    &quit_i,
                ],
            )?;

            let icon = make_tray_image();
            let _tray = TrayIconBuilder::with_id("main-tray")
                .icon(icon)
                .menu(&menu)
                .show_menu_on_left_click(false)
                .tooltip("پروانه‌های باغ — روی دسکتاپ")
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => set_visible(app, true),
                    "hide" => set_visible(app, false),
                    "pause" => {
                        let st = get_state(app);
                        let cur = lock_bool(&st.paused, false);
                        set_paused(app, !cur);
                    }
                    "spawn" => {
                        set_visible(app, true);
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.emit("mate:command", json!({"action": "spawn"}));
                        }
                    }
                    "import" => import_collection(app),
                    "about" => show_about(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        let st = get_state(app);
                        let cur = lock_bool(&st.visible, true);
                        set_visible(app, !cur);
                    }
                })
                .build(&handle)?;

            let _ = handle.emit("mate:ready", json!({}));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Butterfly Garden Mate");
}
