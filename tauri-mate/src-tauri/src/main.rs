//! Butterfly Garden Mate — butterflies from your garden fly over the Windows desktop.
//!
//! Lifetime rule followed everywhere in this file: a `MutexGuard` is never the tail
//! expression of a block. It is always bound to a named local declared *after* the
//! state it borrows from, so it is dropped before that state goes away.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, Wry};
use tauri_plugin_single_instance::init as single_instance_init;

type HitBoxes = Arc<Mutex<Vec<[f64; 4]>>>;

struct State {
    collection: Arc<Mutex<Option<Value>>>,
    paused: Arc<Mutex<bool>>,
    visible: Arc<Mutex<bool>>,
    hitboxes: HitBoxes,
}

/// Everything the tray needs to stay alive. Leaked on purpose at the end of
/// `setup`: dropping a `TrayIcon` removes it from the notification area, which
/// is why the first versions showed nothing at all.
struct TrayKeeper {
    _tray: TrayIcon<Wry>,
    _menu: Menu<Wry>,
    _items: Vec<MenuItem<Wry>>,
}

/* ------------------------------------------------------------------ */
/* state access — every guard is a named, non-tail local               */
/* ------------------------------------------------------------------ */

fn flag_value(arc: &Arc<Mutex<bool>>, fallback: bool) -> bool {
    let locked = arc.lock();
    let value = match locked {
        Ok(guard) => *guard,
        Err(_) => fallback,
    };
    value
}

fn set_flag(arc: &Arc<Mutex<bool>>, value: bool) {
    let locked = arc.lock();
    if let Ok(mut guard) = locked {
        *guard = value;
    }
}

fn collection_count(app: &AppHandle) -> usize {
    let state = app.state::<State>();
    let locked = state.collection.lock();
    let count = match locked {
        Ok(guard) => guard
            .as_ref()
            .and_then(|doc| doc.get("species"))
            .and_then(|list| list.as_array())
            .map(|list| list.len())
            .unwrap_or(0),
        Err(_) => 0,
    };
    count
}

fn store_collection(app: &AppHandle, value: Option<Value>) {
    let state = app.state::<State>();
    let locked = state.collection.lock();
    if let Ok(mut guard) = locked {
        *guard = value;
    }
}

fn any_hit(boxes: &HitBoxes, x: f64, y: f64) -> bool {
    let locked = boxes.lock();
    let hit = match locked {
        Ok(list) => list
            .iter()
            .any(|b| x >= b[0] && x <= b[0] + b[2] && y >= b[1] && y <= b[1] + b[3]),
        Err(_) => false,
    };
    hit
}

/* ------------------------------------------------------------------ */
/* collection files                                                    */
/* ------------------------------------------------------------------ */

fn data_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok()
}

fn candidate_paths(app: &AppHandle) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join("garden-collection.json"));
        }
    }
    if let Some(dir) = data_dir(app) {
        paths.push(dir.join("collection.json"));
    }
    if let Ok(doc) = app.path().document_dir() {
        paths.push(doc.join("ButterflyGarden").join("garden-collection.json"));
    }
    paths
}

fn parse_collection(text: &str) -> Option<Value> {
    let doc: Value = serde_json::from_str(text).ok()?;
    if doc.get("species").and_then(|s| s.as_array()).is_some() {
        Some(doc)
    } else {
        None
    }
}

fn read_collection(app: &AppHandle) -> Option<Value> {
    let paths = candidate_paths(app);
    for path in paths {
        if let Ok(text) = fs::read_to_string(&path) {
            if let Some(doc) = parse_collection(&text) {
                return Some(doc);
            }
        }
    }
    None
}

fn save_collection(app: &AppHandle, doc: &Value) -> bool {
    if let Some(dir) = data_dir(app) {
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("collection.json");
        let body = serde_json::to_string_pretty(doc).unwrap_or_default();
        if fs::write(&path, body).is_ok() {
            return true;
        }
    }
    false
}

/* ------------------------------------------------------------------ */
/* app actions                                                         */
/* ------------------------------------------------------------------ */

fn emit_collection(app: &AppHandle, doc: Option<&Value>) {
    if let Some(window) = app.get_webview_window("main") {
        let payload = match doc {
            Some(value) => value.clone(),
            None => json!({ "species": [] }),
        };
        let _ = window.emit("mate:collection", payload);
    }
}

fn apply_visible(app: &AppHandle, visible: bool) {
    let state = app.state::<State>();
    set_flag(&state.visible, visible);
    if let Some(window) = app.get_webview_window("main") {
        if visible {
            // Drop the layered/click-through style before showing; otherwise a
            // hidden transparent WebView2 window can come back invisible. The
            // cursor watcher re-applies click-through a moment later.
            let _ = window.set_ignore_cursor_events(false);
            let _ = window.show();
        } else {
            let _ = window.hide();
        }
    }
}

fn apply_paused(app: &AppHandle, paused: bool) {
    let state = app.state::<State>();
    set_flag(&state.paused, paused);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.emit("mate:command", json!({ "action": "pause", "value": paused }));
    }
}

fn toggle_paused(app: &AppHandle) {
    let state = app.state::<State>();
    let current = flag_value(&state.paused, false);
    apply_paused(app, !current);
}

fn import_collection(app: &AppHandle) {
    let picked = rfd::FileDialog::new()
        .add_filter("Garden collection", &["json"])
        .pick_file();

    let path = match picked {
        Some(path) => path,
        None => return,
    };

    let parsed = fs::read_to_string(&path)
        .ok()
        .and_then(|text| parse_collection(&text));

    match parsed {
        Some(doc) => {
            save_collection(app, &doc);
            store_collection(app, Some(doc.clone()));
            emit_collection(app, Some(&doc));
        }
        None => {
            let _ = rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("Butterfly Garden Mate")
                .set_description("این فایل کالکشن معتبر نیست. فایل garden-collection.json دانلودشده از باغ را انتخاب کن.")
                .show();
        }
    }
}

fn show_about(app: &AppHandle) {
    let count = collection_count(app);
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Info)
        .set_title("Butterfly Garden Mate")
        .set_description(format!(
            "گونه‌های موجود در کالکشن: {}\n\nروی پروانه کلیک کن تا فرار کند؛ بقیه‌ی کلیک‌ها به برنامه‌های زیر می‌رسند.\nبرای خروج از آیکون پروانه کنار ساعت ویندوز، گزینه‌ی خروج را بزن.",
            count
        ))
        .show();
}

/* ------------------------------------------------------------------ */
/* commands                                                            */
/* ------------------------------------------------------------------ */

#[tauri::command]
fn get_init(app: AppHandle) -> Value {
    let found = read_collection(&app);
    store_collection(&app, found.clone());
    json!({ "collection": found.unwrap_or_else(|| json!({ "species": [] })) })
}

/// The web layer reports where the butterflies currently are, so the native side
/// can toggle click-through only while the pointer is over one.
#[tauri::command]
fn set_hitboxes(app: AppHandle, boxes: Vec<Vec<f64>>) {
    let parsed: Vec<[f64; 4]> = boxes
        .into_iter()
        .filter(|b| b.len() >= 4)
        .map(|b| [b[0], b[1], b[2], b[3]])
        .collect();

    let state = app.state::<State>();
    let arc = Arc::clone(&state.hitboxes);
    let locked = arc.lock();
    if let Ok(mut guard) = locked {
        *guard = parsed;
    }
}

/* ------------------------------------------------------------------ */
/* click-through watcher                                               */
/* ------------------------------------------------------------------ */

fn start_cursor_watch(window: WebviewWindow<Wry>, boxes: HitBoxes) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(70));

        let cursor = match window.cursor_position() {
            Ok(pos) => pos,
            Err(_) => continue,
        };
        let origin = match window.outer_position() {
            Ok(pos) => pos,
            Err(_) => continue,
        };

        // The web layer reports hitboxes in CSS (logical) pixels, while the
        // cursor and window origin are physical pixels. Convert to logical so
        // hit-testing is correct on scaled displays (125%/150%/...).
        let scale = window.scale_factor().unwrap_or(1.0);
        let x = (cursor.x - f64::from(origin.x)) / scale;
        let y = (cursor.y - f64::from(origin.y)) / scale;
        let want_ignore = !any_hit(&boxes, x, y);

        let target = window.clone();
        let _ = window.run_on_main_thread(move || {
            let _ = target.set_ignore_cursor_events(want_ignore);
        });
    });
}

/* ------------------------------------------------------------------ */
/* tray icon                                                           */
/* ------------------------------------------------------------------ */

fn tray_image() -> Image<'static> {
    let size: i32 = 32;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let inside = |x: i32, y: i32, cx: f32, cy: f32, rx: f32, ry: f32| -> bool {
        let dx = (x as f32 - cx) / rx;
        let dy = (y as f32 - cy) / ry;
        dx * dx + dy * dy < 1.0
    };

    for y in 0..size {
        for x in 0..size {
            let offset = ((y * size + x) * 4) as usize;
            let mut color: Option<(u8, u8, u8)> = None;

            if inside(x, y, 9.0, 13.0, 8.0, 7.0)
                || inside(x, y, 10.0, 21.0, 7.0, 5.5)
                || inside(x, y, 23.0, 13.0, 8.0, 7.0)
                || inside(x, y, 22.0, 21.0, 7.0, 5.5)
            {
                color = Some((246, 140, 60));
            }
            if (x - 16).abs() <= 1 && (7..=26).contains(&y) {
                color = Some((40, 32, 44));
            }
            if (x - 16) * (x - 16) + (y - 6) * (y - 6) <= 4 {
                color = Some((40, 32, 44));
            }

            if let Some((r, g, b)) = color {
                pixels[offset] = r;
                pixels[offset + 1] = g;
                pixels[offset + 2] = b;
                pixels[offset + 3] = 255;
            }
        }
    }

    Image::new_owned(pixels, size as u32, size as u32)
}

fn build_tray(app: &AppHandle) -> tauri::Result<TrayKeeper> {
    let show_item = MenuItem::with_id(app, "show", "نمایش پروانه‌ها", true, None::<&str>)?;
    let hide_item = MenuItem::with_id(app, "hide", "پنهان کردن", true, None::<&str>)?;
    let pause_item = MenuItem::with_id(app, "pause", "مکث / ادامه", true, None::<&str>)?;
    let spawn_item = MenuItem::with_id(app, "spawn", "یک پروانه‌ی تازه", true, None::<&str>)?;
    let import_item =
        MenuItem::with_id(app, "import", "وارد کردن فایل کالکشن باغ…", true, None::<&str>)?;
    let about_item = MenuItem::with_id(app, "about", "درباره", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "خروج", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &show_item,
            &hide_item,
            &pause_item,
            &spawn_item,
            &import_item,
            &about_item,
            &quit_item,
        ],
    )?;

    let tray = TrayIconBuilder::with_id("garden-tray")
        .icon(tray_image())
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("پروانه‌های باغ — روی دسکتاپ")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => apply_visible(app, true),
            "hide" => apply_visible(app, false),
            "pause" => toggle_paused(app),
            "spawn" => {
                apply_visible(app, true);
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.emit("mate:command", json!({ "action": "spawn" }));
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
                let state = app.state::<State>();
                let current = flag_value(&state.visible, true);
                apply_visible(app, !current);
            }
        })
        .build(app)?;

    Ok(TrayKeeper {
        _tray: tray,
        _menu: menu,
        _items: vec![
            show_item,
            hide_item,
            pause_item,
            spawn_item,
            import_item,
            about_item,
            quit_item,
        ],
    })
}

/* ------------------------------------------------------------------ */

fn main() {
    tauri::Builder::default()
        .plugin(single_instance_init(|app, _args, _cwd| {
            apply_visible(app, true);
        }))
        .manage(State {
            collection: Arc::new(Mutex::new(None)),
            paused: Arc::new(Mutex::new(false)),
            visible: Arc::new(Mutex::new(true)),
            hitboxes: Arc::new(Mutex::new(Vec::new())),
        })
        .invoke_handler(tauri::generate_handler![get_init, set_hitboxes])
        .setup(|app| {
            let handle = app.handle().clone();

            let window = match handle.get_webview_window("main") {
                Some(window) => window,
                None => return Ok(()),
            };

            // Cover the primary monitor: transparent, always on top, click-through.
            if let Ok(Some(monitor)) = handle.primary_monitor() {
                let size = monitor.size();
                let position = monitor.position();
                let _ = window.set_position(tauri::PhysicalPosition::new(position.x, position.y));
                let _ = window.set_size(tauri::PhysicalSize::new(size.width, size.height));
            }
            // Show the window FIRST, then make it click-through. On Windows
            // `set_ignore_cursor_events(true)` adds WS_EX_LAYERED to the window.
            // A layered window that is first shown while still hidden is never
            // composed (tao never calls SetLayeredWindowAttributes), so the
            // butterflies would never appear. Showing first and only then turning
            // on click-through is the pattern that actually renders.
            let _ = window.show();
            let _ = window.set_ignore_cursor_events(true);

            // Leak the tray handles so they live as long as the process. Without
            // this the icon is dropped here and silently disappears.
            match build_tray(&handle) {
                Ok(keeper) => {
                    Box::leak(Box::new(keeper));
                }
                Err(err) => eprintln!("tray icon unavailable: {err}"),
            }

            // Butterflies start flying even before a collection is imported.
            let _ = window.emit("mate:ready", json!({}));

            let boxes = {
                let state = handle.state::<State>();
                Arc::clone(&state.hitboxes)
            };
            start_cursor_watch(window, boxes);

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Butterfly Garden Mate");
}
