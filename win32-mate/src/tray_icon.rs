//! A tray icon drawn as a 32x32 ARGB bitmap, made into an HICON.
//!
//! A stock icon would be a plain grey square in the notification area and
//! wouldn't say what the app is. This paints the same butterfly glyph the
//! garden uses, in the app's orange.

use std::ptr;

use crate::win32::*;

fn set(px: &mut [u8], size: usize, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
    if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 {
        return;
    }
    let o = ((y as usize) * size + x as usize) * 4;
    // Windows icons are BGRA, premultiplied-free (straight alpha).
    px[o] = b;
    px[o + 1] = g;
    px[o + 2] = r;
    px[o + 3] = a;
}

fn inside(x: i32, y: i32, cx: f32, cy: f32, rx: f32, ry: f32) -> bool {
    let dx = (x as f32 - cx) / rx;
    let dy = (y as f32 - cy) / ry;
    dx * dx + dy * dy < 1.0
}

/// Build the butterfly tray icon. The returned HICON is owned by the caller.
pub unsafe fn make_icon() -> HICON {
    const S: usize = 32;
    let mut px = vec![0u8; S * S * 4];

    for y in 0..S as i32 {
        for x in 0..S as i32 {
            // Four wing lobes, as in the garden's own tray glyph.
            let wings = inside(x, y, 9.0, 13.0, 8.0, 7.0)
                || inside(x, y, 10.0, 21.0, 7.0, 5.5)
                || inside(x, y, 23.0, 13.0, 8.0, 7.0)
                || inside(x, y, 22.0, 21.0, 7.0, 5.5);
            if wings {
                set(&mut px, S, x, y, 246, 140, 60, 255);
            }
        }
    }

    // Body and head in the dark ink the garden uses for the body.
    for y in 0..S as i32 {
        for x in 0..S as i32 {
            if (x - 16).abs() <= 1 && (7..=26).contains(&y) {
                set(&mut px, S, x, y, 40, 32, 44, 255);
            }
            if (x - 16) * (x - 16) + (y - 6) * (y - 6) <= 4 {
                set(&mut px, S, x, y, 40, 32, 44, 255);
            }
        }
    }

    // CreateIcon from the straight-alpha RGBA... but CreateIcon wants XOR
    // bitmap in 1-bit per pixel. The simplest correct path is a colour bitmap
    // with alpha via CreateIconIndirect.
    let and_mask_stride = ((S + 31) / 32) * 4;
    let and_mask = vec![0u8; and_mask_stride * S];

    let hbm_color = CreateBitmap(
        S as i32,
        S as i32,
        1,
        32,
        px.as_ptr() as *const std::ffi::c_void,
    );
    if hbm_color.is_null() {
        return ptr::null_mut();
    }

    let hbm_mask = CreateBitmap(
        S as i32,
        S as i32,
        1,
        1,
        and_mask.as_ptr() as *const std::ffi::c_void,
    );
    if hbm_mask.is_null() {
        DeleteObject(hbm_color as HANDLE);
        return ptr::null_mut();
    }

    let mut ii: ICONINFO = std::mem::zeroed();
    ii.fIcon = 1;
    ii.hbmMask = hbm_mask;
    ii.hbmColor = hbm_color;

    let icon = CreateIconIndirect(&ii);

    DeleteObject(hbm_color as HANDLE);
    DeleteObject(hbm_mask as HANDLE);

    icon
}
