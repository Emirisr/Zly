//! Ultra-fast (~10ms) pure-GDI Freeze-Frame Transition Curtain (`DesktopTransitionCurtain`).
//!
//! Masks controlled `explorer.exe` restarts on Zly startup & shutdown so the user NEVER sees
//! taskbar blinking, black desktop flashes, or disappearing icons — instead experiencing a
//! silky 130ms crossfade directly between the Windows desktop and Zly shell.
//!
//! Guarantees:
//! - Zero DX12 dependency (works before GPU init on startup and after GPU teardown on exit).
//! - RAII `Drop` always destroys the topmost curtain window even on panic (cannot stay stuck).

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EndPaint, GetDC, HBITMAP, HDC, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_TOPMOST,
    LWA_ALPHA, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
    SetWindowPos, ShowWindow, TranslateMessage, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_PAINT,
    WM_USER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

use super::Win32Shell;

const WM_CURTAIN_FADE_CLOSE: u32 = WM_USER + 77;
const CURTAIN_CLASS: windows::core::PCWSTR = w!("ZlyDesktopTransitionCurtain");

static CLASS_REGISTERED: OnceLock<()> = OnceLock::new();
static ACTIVE_BITMAP: AtomicIsize = AtomicIsize::new(0);
static ACTIVE_SIZE_W: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static ACTIVE_SIZE_H: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// RAII freeze-frame fullscreen curtain masking Explorer shell transitions.
pub struct DesktopTransitionCurtain {
    hwnd: Arc<AtomicIsize>,
    closed: AtomicBool,
    thread: Option<JoinHandle<()>>,
}

impl DesktopTransitionCurtain {
    /// Captures the live primary monitor desktop into an in-memory GDI `HBITMAP` (~8–14 ms)
    /// and immediately displays a click-through topmost frozen curtain over it.
    pub fn capture_and_show() -> Option<Self> {
        let metrics = Win32Shell::primary_monitor_metrics();
        let x = metrics.mon_x;
        let y = metrics.mon_y;
        let w = metrics.mon_w as i32;
        let h = metrics.mon_h as i32;
        if w <= 0 || h <= 0 {
            return None;
        }

        let bmp_raw = capture_monitor_bitmap(x, y, w, h)?;
        let hwnd_slot = Arc::new(AtomicIsize::new(0));
        let ready = Arc::new(AtomicBool::new(false));
        let hwnd_bg = Arc::clone(&hwnd_slot);
        let ready_bg = Arc::clone(&ready);

        let handle = std::thread::Builder::new()
            .name("zly-transition-curtain".into())
            .spawn(move || unsafe {
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                CLASS_REGISTERED.get_or_init(|| {
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(curtain_wnd_proc),
                        hInstance: hinst.into(),
                        lpszClassName: CURTAIN_CLASS,
                        ..Default::default()
                    };
                    let _ = RegisterClassW(&wc);
                });

                ACTIVE_BITMAP.store(bmp_raw, Ordering::Release);
                ACTIVE_SIZE_W.store(w, Ordering::Release);
                ACTIVE_SIZE_H.store(h, Ordering::Release);

                let ex = WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT;
                let Ok(hwnd) = CreateWindowExW(
                    ex,
                    CURTAIN_CLASS,
                    w!("Zly Curtain"),
                    WS_POPUP,
                    x,
                    y,
                    w,
                    h,
                    None,
                    None,
                    Some(hinst.into()),
                    None,
                ) else {
                    free_bitmap(bmp_raw);
                    ACTIVE_BITMAP.store(0, Ordering::Release);
                    ready_bg.store(true, Ordering::Release);
                    return;
                };

                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                // Force immediate synchronous WM_PAINT before unblocking caller so screen is
                // 100% covered BEFORE Explorer receives its exit message!
                let _ = windows::Win32::Graphics::Gdi::UpdateWindow(hwnd);

                hwnd_bg.store(hwnd.0 as isize, Ordering::Release);
                ready_bg.store(true, Ordering::Release);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                let leftover = ACTIVE_BITMAP.swap(0, Ordering::AcqRel);
                if leftover != 0 {
                    free_bitmap(leftover);
                }
            })
            .ok()?;

        // Wait briefly (usually 1–4 ms) until the curtain is painted & topmost on screen.
        for _ in 0..80 {
            if ready.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }

        if hwnd_slot.load(Ordering::Acquire) == 0 {
            let _ = handle.join();
            return None;
        }

        Some(Self {
            hwnd: hwnd_slot,
            closed: AtomicBool::new(false),
            thread: Some(handle),
        })
    }

    /// Smoothly crossfades the frozen desktop curtain out over `fade_ms` milliseconds and
    /// releases all GDI & Win32 window resources cleanly.
    pub fn fade_out_and_close(mut self, fade_ms: u32) {
        self.closed.store(true, Ordering::Release);
        let raw = self.hwnd.swap(0, Ordering::AcqRel);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(raw as *mut _)),
                    WM_CURTAIN_FADE_CLOSE,
                    WPARAM(fade_ms as usize),
                    LPARAM(0),
                );
            }
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

impl Drop for DesktopTransitionCurtain {
    fn drop(&mut self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let raw = self.hwnd.swap(0, Ordering::AcqRel);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

fn capture_monitor_bitmap(x: i32, y: i32, w: i32, h: i32) -> Option<isize> {
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            return None;
        }
        let bmp = CreateCompatibleBitmap(screen_dc, w, h);
        if bmp.is_invalid() {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        }
        let prev = SelectObject(mem_dc, bmp.into());
        let ok = BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), x, y, SRCCOPY).is_ok();
        let _ = SelectObject(mem_dc, prev);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
        if ok {
            Some(bmp.0 as isize)
        } else {
            let _ = DeleteObject(bmp.into());
            None
        }
    }
}

unsafe fn free_bitmap(raw: isize) {
    if raw != 0 {
        unsafe {
            let _ = DeleteObject(HBITMAP(raw as *mut _).into());
        }
    }
}

unsafe extern "system" fn curtain_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc: HDC = BeginPaint(hwnd, &mut ps);
            let bmp_raw = ACTIVE_BITMAP.load(Ordering::Acquire);
            if bmp_raw != 0 && !hdc.is_invalid() {
                let w = ACTIVE_SIZE_W.load(Ordering::Acquire);
                let h = ACTIVE_SIZE_H.load(Ordering::Acquire);
                let mem_dc = CreateCompatibleDC(Some(hdc));
                if !mem_dc.is_invalid() {
                    let prev = SelectObject(mem_dc, HBITMAP(bmp_raw as *mut _).into());
                    let _ = BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY);
                    let _ = SelectObject(mem_dc, prev);
                    let _ = DeleteDC(mem_dc);
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        },
        WM_CURTAIN_FADE_CLOSE => unsafe {
            let fade_ms = (wparam.0 as u64).clamp(40, 260);
            let steps = 9u64;
            let step_dur = Duration::from_millis((fade_ms / steps).max(8));
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                // Smooth cubic ease-out alpha dissolution
                let ease = 1.0 - t * t * (3.0 - 2.0 * t);
                let alpha = (ease * 255.0).round().clamp(0.0, 255.0) as u8;
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
                if i < steps {
                    std::thread::sleep(step_dur);
                }
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        },
        WM_CLOSE => unsafe {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        },
        WM_DESTROY => unsafe {
            let _ = RECT::default();
            PostQuitMessage(0);
            LRESULT(0)
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
