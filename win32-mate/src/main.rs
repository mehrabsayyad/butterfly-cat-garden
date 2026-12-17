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
    // A headless check that the art actually renders. Building is not enough:
    // a path-parsing slip would leave every butterfly invisible, which is the
    // exact failure mode this build exists to rule out. CI runs this.
    if std::env::args().any(|a| a == "--selftest") {
        std::process::exit(selftest());
    }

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

/// Render every species and report how many opaque pixels each frame has.
///
/// Any species that renders empty means its art silently stopped working, so
/// the process exits non-zero and the build fails instead of shipping an exe
/// that draws nothing.
fn selftest() -> i32 {
    println!("rendering every species at 2x and counting drawn pixels");
    let mut failures = 0;
    let mut total_pixels = 0u64;

    for sp in species::SPECIES {
        match draw::render_art(sp.id, 2.0) {
            Some(art) => {
                let mut worst = u64::MAX;
                let mut frames_drawn = 0;
                for frame in art.frames() {
                    let opaque = frame
                        .data()
                        .chunks_exact(4)
                        .filter(|px| px[3] > 24)
                        .count() as u64;
                    total_pixels += opaque;
                    worst = worst.min(opaque);
                    if opaque > 0 {
                        frames_drawn += 1;
                    }
                }
                let frames = art.frames().len();
                let ok = frames_drawn == frames && worst > 40;
                println!(
                    "  {:<20} frames={}/{} opaque_px_min={} => {}",
                    sp.id,
                    frames_drawn,
                    frames,
                    worst,
                    if ok { "ok" } else { "EMPTY" }
                );
                if !ok {
                    failures += 1;
                }
            }
            None => {
                println!("  {:<20} FAILED TO RENDER", sp.id);
                failures += 1;
            }
        }
    }

    // Every frame must draw something, and the whole garden must be more than
    // a few stray pixels.
    if total_pixels < 10_000 {
        println!("FAIL: only {total_pixels} opaque pixels across all species");
        failures += 1;
    }

    if failures == 0 {
        println!("selftest passed: {total_pixels} opaque pixels across all frames");
        0
    } else {
        println!("selftest FAILED: {failures} species did not draw");
        1
    }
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
