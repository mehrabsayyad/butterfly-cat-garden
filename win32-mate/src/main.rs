//! Butterfly Garden Mate — the native Windows build.
//!
//! Why this exists: the Electron and Tauri builds both put a web engine
//! between the garden's art and the desktop. Both looked correct and both
//! could still show nothing at all on a given Windows machine, because the
//! chain was long: transparent WebView surface -> window manager composition
//! -> click-through layering. Any link failing gives a silent blank desktop.
//!
//! This build has no web engine. It parses the garden's own vector art into
//! `tiny-skia` paths, paints the butterflies into a 32-bit DIB, and commits
//! that frame with `UpdateLayeredWindowIndirect` on a per-pixel-alpha topmost
//! window. There is no intermediate surface left to fail.
//!
//! Usage:
//!   ButterflyGardenMate.exe                       demo butterflies
//!   ButterflyGardenMate.exe garden-collection.json  your own collection

#![windows_subsystem = "windows"]
#![allow(clippy::missing_safety_doc)]

mod draw;
mod overlay;
mod species;
mod svgpath;
mod tray_icon;
mod win32;

use std::path::PathBuf;

fn main() {
    // Keep to one running copy, or every launch stacks another click-through
    // full-screen layered window on top of the last.
    if already_running() {
        return;
    }

    let collection = find_collection();
    let ids = collection
        .as_deref()
        .map(read_species)
        .unwrap_or_default();

    std::process::exit(overlay::run(ids));
}

/// Respect a collection file passed on the command line, else look next to the
/// exe, which is how the portable build is meant to be used.
fn find_collection() -> Option<PathBuf> {
    if let Some(arg) = std::env::args().nth(1) {
        let p = PathBuf::from(arg);
        if p.is_file() {
            return Some(p);
        }
    }

    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let candidate = dir.join("garden-collection.json");
    candidate.is_file().then_some(candidate)
}

fn read_species(path: &std::path::Path) -> Vec<String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let doc: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    doc.get("species")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .filter(|id| species::by_id(id).is_some())
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(windows)]
fn already_running() -> bool {
    use std::ffi::c_void;

    extern "system" {
        fn CreateMutexW(
            lpMutexAttributes: *const c_void,
            bInitialOwner: i32,
            lpName: *const u16,
        ) -> *mut c_void;
        fn GetLastError() -> u32;
    }

    const ERROR_ALREADY_EXISTS: u32 = 183;

    let name: Vec<u16> = "Global\\ButterflyGardenMateNative"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        GetLastError() == ERROR_ALREADY_EXISTS
    }
}

#[cfg(not(windows))]
fn already_running() -> bool {
    false
}
