//! The overlay window: per-pixel-alpha layered window, painted natively.
//!
//! This build exists because the WebView route never showed a pixel on some
//! Windows machines: a transparent web surface, a GPU-composited window and
//! click-through were all in the path between the art and the screen. Here
//! there is no web surface and no GPU compositing. We own a 32-bit DIB, paint
//! the butterflies into it with tiny-skia, and hand the finished frame to the
//! compositor with `UpdateLayeredWindowIndirect`, which is the documented way
//! to show a per-pixel-alpha top-level window.

use std::ptr;

use tiny_skia::{Color, Pixmap};

use crate::draw::{self, Art};
use crate::species::{by_id, DEMO, SPECIES};
use crate::tray_icon::make_icon;
use crate::win32::*;

const WM_TRAY: u32 = WM_APP + 1;
const TIMER_ANIM: usize = 1;

const ID_TOGGLE: usize = 100;
const ID_PAUSE: usize = 101;
const ID_QUIT: usize = 102;
/// Summon commands start here, one per species in the submenu.
const ID_SUMMON_BASE: usize = 1000;

#[derive(Clone, Copy)]
struct Bounds {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

fn screen_bounds() -> Bounds {
    unsafe {
        if GetSystemMetrics(SM_CMONITORS) > 1 {
            Bounds {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                w: GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
                h: GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
            }
        } else {
            Bounds {
                x: 0,
                y: 0,
                w: GetSystemMetrics(SM_CXSCREEN).max(1),
                h: GetSystemMetrics(SM_CYSCREEN).max(1),
            }
        }
    }
}

struct Flyer {
    art: usize,
    species: String,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    wing_phase: f32,
    wing_speed: f32,
    bob: f32,
    size: f32,
    /// Spawned because the user named it, so the population trim leaves it be.
    summoned: bool,
}

pub struct Overlay {
    hwnd: HWND,
    mem_dc: HDC,
    dib: HBITMAP,
    bits: *mut u8,
    width: u32,
    height: u32,
    surface: Pixmap,
    flies: Vec<Flyer>,
    arts: Vec<Art>,
    allowed: Vec<String>,
    paused: bool,
    hidden: bool,
    last_tick: u32,
    since_refresh: u32,
    tray_hicon: HICON,
    last_present_ok: bool,
}

/// The overlay lives for the length of the process and the window procedure
/// reaches it through this pointer. It is only ever written on the UI thread,
/// before the message loop starts, and read from that same thread.
static mut OVERLAY: *mut Overlay = ptr::null_mut();

impl Overlay {
    unsafe fn create() -> Option<Box<Overlay>> {
        let b = screen_bounds();
        let width = b.w as u32;
        let height = b.h as u32;

        let hinstance = GetModuleHandleW(ptr::null());
        let class_name = wide("ButterflyGardenMateOverlayWnd");

        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        // Layered for per-pixel alpha, topmost so it floats over everything,
        // transparent so clicks pass through to whatever is underneath,
        // tool-window and no-activate so it never appears in the taskbar or
        // steals focus from the app the user is actually typing in.
        let ex_style =
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;

        let hwnd = CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            wide("Butterfly Garden Mate").as_ptr(),
            WS_POPUP,
            b.x,
            b.y,
            b.w,
            b.h,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return None;
        }

        let mut overlay = Box::new(Overlay {
            hwnd,
            mem_dc: ptr::null_mut(),
            dib: ptr::null_mut(),
            bits: ptr::null_mut(),
            width,
            height,
            surface: Pixmap::new(width, height)?,
            flies: Vec::new(),
            arts: Vec::new(),
            allowed: Vec::new(),
            paused: false,
            hidden: false,
            last_tick: GetTickCount(),
            since_refresh: 0,
            tray_hicon: ptr::null_mut(),
            last_present_ok: false,
        });

        overlay.rebuild_surface(width, height)?;
        overlay.render_all_art();
        overlay.since_refresh = 999;
        overlay.refresh_population(false);

        // Paint one frame before showing: a layered window with no committed
        // content shows nothing at all.
        overlay.tick(0.016);
        overlay.last_present_ok = overlay.present();

        ShowWindow(hwnd, 4 /* SW_SHOWNOACTIVATE */);
        SetTimer(hwnd, TIMER_ANIM, 16, ptr::null_mut());

        Some(overlay)
    }

    unsafe fn rebuild_surface(&mut self, width: u32, height: u32) -> Option<()> {
        if !self.mem_dc.is_null() {
            DeleteDC(self.mem_dc);
            self.mem_dc = ptr::null_mut();
        }
        if !self.dib.is_null() {
            DeleteObject(self.dib as HANDLE);
            self.dib = ptr::null_mut();
        }

        let screen_dc = GetDC(ptr::null_mut());
        let mem_dc = CreateCompatibleDC(screen_dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
        if mem_dc.is_null() {
            return None;
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width as i32;
        // Negative height means top-down rows, matching tiny-skia's layout.
        bmi.bmiHeader.biHeight = -(height as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut std::ffi::c_void = ptr::null_mut();
        let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            return None;
        }
        SelectObject(mem_dc, dib as HANDLE);

        self.mem_dc = mem_dc;
        self.dib = dib;
        self.bits = bits as *mut u8;
        self.width = width;
        self.height = height;
        self.surface = Pixmap::new(width, height)?;
        Some(())
    }

    /// Copy the painted surface into the DIB and hand it to the compositor.
    fn present(&self) -> bool {
        if self.bits.is_null() || self.mem_dc.is_null() {
            return false;
        }
        let src = self.surface.data();
        let len = src.len().min((self.width as usize) * (self.height as usize) * 4);

        unsafe {
            // tiny-skia gives premultiplied RGBA; a layered window wants
            // premultiplied BGRA. Same channels, red and blue swapped.
            ptr::copy_nonoverlapping(src.as_ptr(), self.bits, len);
            for i in (0..len).step_by(4) {
                let r = *self.bits.add(i);
                *self.bits.add(i) = *self.bits.add(i + 2);
                *self.bits.add(i + 2) = r;
            }

            let size = SIZE { cx: self.width as i32, cy: self.height as i32 };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA,
            };
            let info = UPDATELAYEREDWINDOWINFO {
                cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                hdcDst: ptr::null_mut(),
                // A non-null pptDst MOVES the window to that point. The window
                // is positioned by CreateWindowEx and SetWindowPos instead, so
                // pass null here or the overlay would jump to (0, 0) and sit
                // misaligned on a multi-monitor desktop with a negative origin.
                pptDst: ptr::null(),
                psize: &size,
                hdcSrc: self.mem_dc,
                pptSrc: &pt_src,
                crKey: 0,
                pblend: &blend,
                dwFlags: ULW_ALPHA,
                prcDirty: ptr::null(),
            };
            UpdateLayeredWindowIndirect(self.hwnd, &info) != 0
        }
    }

    fn render_all_art(&mut self) {
        self.arts.clear();
        for sp in SPECIES {
            if let Some(art) = draw::render_art(sp.id, 2.0) {
                self.arts.push(art);
            }
        }
    }

    fn art_index(&self, id: &str) -> Option<usize> {
        SPECIES
            .iter()
            .position(|s| s.id == id)
            .filter(|i| *i < self.arts.len())
    }

    pub fn set_collection(&mut self, ids: Vec<String>) {
        self.allowed = ids;
        self.refresh_population(true);
    }

    fn target_population(&self) -> usize {
        let n = self.allowed.len();
        if n == 0 {
            return 4;
        }
        ((n + 1) / 2 + 2).clamp(4, 12)
    }

    fn spawn(&mut self) {
        if self.arts.is_empty() {
            return;
        }
        let id = if self.allowed.is_empty() {
            DEMO[fast_rand(DEMO.len())].to_string()
        } else {
            self.allowed[fast_rand(self.allowed.len())].clone()
        };
        self.spawn_of(&id);
    }

    /// Put one butterfly of a named species on screen.
    ///
    /// Summoned butterflies enter low and drift upward, which reads as arriving
    /// rather than simply fading in, and are marked so the population trim
    /// below never takes them away before the user has seen them.
    fn spawn_of(&mut self, id: &str) {
        let idx = match self.art_index(id) {
            Some(i) => i,
            None => return,
        };

        let size_base = by_id(id).map(|s| s.size).unwrap_or(1.0);
        // The overlay spans the whole desktop, so size against the panel width
        // rather than assuming 1920 pixels.
        let unit = (self.width as f32 / 1920.0).clamp(0.75, 2.2);
        let w = 62.0 * size_base * unit;

        let x = (w / 2.0 + 20.0)
            + fast_rand(1000) as f32 / 1000.0 * (self.width as f32 - w - 40.0).max(1.0);
        // Enter from the lower half and rise.
        let y = self.height as f32 * (0.55 + 0.3 * fast_rand(1000) as f32 / 1000.0);

        self.flies.push(Flyer {
            art: idx,
            species: id.to_string(),
            x,
            y,
            vx: (fast_rand(80) as f32 - 40.0) * unit,
            vy: -60.0 * unit,
            wing_phase: fast_rand(97) as f32 / 97.0,
            wing_speed: 0.75 + 0.5 * fast_rand(60) as f32 / 60.0,
            bob: fast_rand(100) as f32 / 100.0 * std::f32::consts::TAU,
            size: w,
            summoned: true,
        });
    }

/// Bring a named species in, and make the arrival unmistakable.
    ///
    /// Calling one that is already flying would otherwise look like nothing
    /// happened at all, so an existing one is nudged into a fresh flight path
    /// from below rather than a second identical butterfly being stacked on it.
    pub fn summon(&mut self, id: &str) {
        if self.hidden {
            self.toggle_hidden();
        }
        self.paused = false;

        if let Some(existing) = self.flies.iter_mut().find(|f| f.species == id) {
            let (w, h) = (self.width as f32, self.height as f32);
            existing.x = w / 2.0 + (fast_rand(200) as f32 - 100.0);
            existing.y = h * 0.8;
            existing.vy = -80.0;
            existing.vx = fast_rand(80) as f32 - 40.0;
            existing.wing_phase = 0.0;
            existing.summoned = true;
            return;
        }

        self.spawn_of(id);
    }

    fn refresh_population(&mut self, drop_disallowed: bool) {
        if drop_disallowed && !self.allowed.is_empty() {
            self.flies
                .retain(|f| f.summoned || self.allowed.iter().any(|id| id == &f.species));
        }
        let target = self.target_population();
        let mut guard = 0;
        while self.flies.len() < target && guard < 64 {
            self.spawn();
            guard += 1;
        }
        // Trim a little over target, but never a butterfly the user asked for.
        while self.flies.len() > target + 3 {
            match self.flies.iter().rposition(|f| !f.summoned) {
                Some(i) => {
                    self.flies.remove(i);
                }
                None => break,
            }
        }
    }

    fn tick(&mut self, dt: f32) {
        let w = self.width as f32;
        let h = self.height as f32;

        self.surface.fill(Color::TRANSPARENT);

        for f in &mut self.flies {
            f.wing_phase = (f.wing_phase + dt * 3.4 * f.wing_speed).rem_euclid(1.0);
            f.bob += dt * 1.7 * f.wing_speed;

            f.vx += (f.bob * 1.6).sin() * 36.0 * dt * f.wing_speed;
            f.vy += (f.bob * 2.1).cos() * 26.0 * dt * f.wing_speed;

            let speed = (f.vx * f.vx + f.vy * f.vy).sqrt();
            let max = 120.0 * f.wing_speed;
            let min = 34.0 * f.wing_speed;
            if speed > max {
                f.vx *= max / speed;
                f.vy *= max / speed;
            } else if speed < min && speed > 0.01 {
                f.vx *= min / speed;
                f.vy *= min / speed;
            }

            f.x += f.vx * dt;
            f.y += f.vy * dt + (f.bob * 3.0).sin() * 22.0 * dt;

            let half = f.size / 2.0 + 8.0;
            if f.x < half {
                f.x = half;
                f.vx = f.vx.abs();
            }
            if f.x > w - half {
                f.x = w - half;
                f.vx = -f.vx.abs();
            }
            if f.y < half {
                f.y = half;
                f.vy = f.vy.abs();
            }
            if f.y > h - half {
                f.y = h - half;
                f.vy = -f.vy.abs();
            }

            let tilt = (f.vx * 0.14).clamp(-24.0, 24.0);
            if let Some(art) = self.arts.get(f.art) {
                draw::draw_butterfly(&mut self.surface, art, f.wing_phase, f.x, f.y, f.size, tilt);
            }
        }
    }

    fn advance(&mut self) {
        let now = unsafe { GetTickCount() };
        let dt = ((now.wrapping_sub(self.last_tick)) as f32 / 1000.0).clamp(0.001, 0.05);
        self.last_tick = now;

        if self.hidden {
            return;
        }
        if !self.paused {
            self.tick(dt);
        }

        self.since_refresh += 1;
        if self.since_refresh > 240 {
            self.since_refresh = 0;
            self.refresh_population(false);
        }

        self.last_present_ok = self.present();
    }

    fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
        unsafe {
            if self.hidden {
                ShowWindow(self.hwnd, 0 /* SW_HIDE */);
            } else {
                ShowWindow(self.hwnd, 4 /* SW_SHOWNOACTIVATE */);
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
                self.present();
            }
        }
    }

    fn on_display_change(&mut self) {
        let b = screen_bounds();
        unsafe {
            SetWindowPos(self.hwnd, HWND_TOPMOST, b.x, b.y, b.w, b.h, SWP_NOACTIVATE);
        }
        unsafe {
            if self.rebuild_surface(b.w as u32, b.h as u32).is_some() {
                self.refresh_population(true);
                self.tick(0.016);
                self.present();
            }
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.hwnd, TIMER_ANIM);
            if !self.mem_dc.is_null() {
                DeleteDC(self.mem_dc);
            }
            if !self.dib.is_null() {
                DeleteObject(self.dib as HANDLE);
            }
            if !self.tray_hicon.is_null() {
                DestroyIcon(self.tray_hicon);
            }
        }
    }
}

/// A small xorshift PRNG, so the overlay needs no `rand` crate.
fn fast_rand(modulus: usize) -> usize {
    use std::cell::Cell;
    thread_local! {
        static STATE: Cell<u64> = const { Cell::new(0x2545_F491_4F6C_DD1D) };
    }
    STATE.with(|s| {
        let mut x = s.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.set(x);
        (x as usize) % modulus.max(1)
    })
}

/* ------------------------------------------------------------------ */
/* window procedure                                                    */
/* ------------------------------------------------------------------ */

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp == TIMER_ANIM => {
            if let Some(overlay) = overlay_mut() {
                overlay.advance();
            }
            0
        }
        WM_DISPLAYCHANGE => {
            if let Some(overlay) = overlay_mut() {
                overlay.on_display_change();
            }
            0
        }
        // The window is click-through; never claim the hit.
        WM_NCHITTEST => HTTRANSPARENT,
        WM_TRAY => {
            let event = (lp as u32) & 0xFFFF;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP {
                show_menu(hwnd);
            }
            0
        }
        WM_DESTROY => {
            remove_tray(hwnd);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn overlay_mut() -> Option<&'static mut Overlay> {
    let p = OVERLAY;
    if p.is_null() {
        None
    } else {
        Some(&mut *p)
    }
}

/// Species ids to show in the summon submenu.
///
/// With an imported collection, only the species the user actually has — in
/// their own collection order, which is the order they saw in the garden.
/// Without one, everything, since the demo butterflies already roam and there
/// is no reason to hide the rest.
fn summon_ids(overlay: Option<&Overlay>) -> Vec<String> {
    match overlay {
        Some(o) if !o.allowed.is_empty() => o.allowed.clone(),
        _ => SPECIES.iter().map(|s| s.id.to_string()).collect(),
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }

    let overlay = overlay_mut();
    let (paused, hidden) = match overlay {
        Some(ref o) => (o.paused, o.hidden),
        None => (false, false),
    };

    AppendMenuW(
        menu,
        MF_STRING,
        ID_TOGGLE,
        wide(if hidden { "نمایش پروانه‌ها" } else { "پنهان کردن" }).as_ptr(),
    );
    AppendMenuW(
        menu,
        MF_STRING,
        ID_PAUSE,
        wide(if paused { "ادامه‌ی پرواز" } else { "مکث" }).as_ptr(),
    );

    // "Which one would you like?" as its own submenu, built from the
    // collection rather than a fixed list.
    let summon = CreatePopupMenu();
    if !summon.is_null() {
        let ids = summon_ids(overlay.as_deref());
        for (i, id) in ids.iter().enumerate() {
            let name = by_id(id).map(|s| s.name).unwrap_or(id);
            AppendMenuW(
                summon,
                MF_STRING,
                ID_SUMMON_BASE + i,
                wide(&format!("{name}  ·  {id}")).as_ptr(),
            );
        }
        // MF_POPUP takes the submenu's handle in place of a command id; the
        // menu system then owns and frees it with its parent.
        AppendMenuW(
            menu,
            MF_POPUP | MF_STRING,
            summon as usize,
            wide(if ids.is_empty() {
                "صدازدن پروانه…"
            } else {
                "صدازدن پروانه — کدوم؟"
            })
            .as_ptr(),
        );
    }

    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    AppendMenuW(menu, MF_STRING, ID_QUIT, wide("خروج").as_ptr());

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);

    // A tray menu needs its owner in the foreground, or it stays up after the
    // user clicks elsewhere. This is the documented workaround.
    SetForegroundWindow(hwnd);

    let cmd = TrackPopupMenu(
        menu,
        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        0,
        hwnd,
        ptr::null(),
    ) as usize;

    // TrackPopupMenu does not post WM_COMMAND when TPM_RETURNCMD is set.
    PostMessageW(hwnd, WM_COMMAND, cmd, 0);
    DestroyMenu(menu);
}

unsafe fn handle_command(id: usize) {
    let overlay = match overlay_mut() {
        Some(o) => o,
        None => return,
    };

    if id >= ID_SUMMON_BASE {
        // The menu was built from this same list a moment ago, so the index
        // still addresses the species the user clicked.
        if let Some(species) = summon_ids(Some(overlay)).get(id - ID_SUMMON_BASE) {
            overlay.summon(species);
        }
        return;
    }

    match id {
        ID_TOGGLE => overlay.toggle_hidden(),
        ID_PAUSE => overlay.paused = !overlay.paused,
        ID_QUIT => PostQuitMessage(0),
        _ => {}
    }
}

unsafe fn add_tray(hwnd: HWND) {
    let hicon = make_icon();

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = hicon;
    fill_wide(&mut nid.szTip, "پروانه‌های باغ — روی دسکتاپ");

    Shell_NotifyIconW(NIM_ADD, &nid);

    if let Some(o) = overlay_mut() {
        o.tray_hicon = hicon;
    }
}

unsafe fn remove_tray(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

/* ------------------------------------------------------------------ */
/* entry point                                                         */
/* ------------------------------------------------------------------ */

pub fn run(collection: Vec<String>) -> i32 {
    unsafe {
        let mut overlay = match Overlay::create() {
            Some(o) => o,
            None => {
                // No window means nothing can be shown; say so rather than
                // exiting silently, which is what made the old build so hard
                // to diagnose.
                let text = wide("پنجره‌ی پروانه‌ها ساخته نشد.");
                MessageBoxW(ptr::null_mut(), text.as_ptr(), wide("Butterfly Garden Mate").as_ptr(), 0x10);
                return 1;
            }
        };

        overlay.set_collection(collection);
        overlay.refresh_population(true);
        overlay.tick(0.016);
        overlay.present();

        let hwnd = overlay.hwnd;
        OVERLAY = &mut *overlay as *mut Overlay;
        // The box is kept alive by the raw pointer until the message loop ends.
        let kept = Box::into_raw(overlay);

        add_tray(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_COMMAND {
                handle_command(msg.wParam);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_tray(hwnd);
        OVERLAY = ptr::null_mut();
        drop(Box::from_raw(kept));
        0
    }
}
