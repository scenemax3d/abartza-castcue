use crate::capture::Area;
use eframe::egui::Context;
use std::{
    cell::{Cell, RefCell},
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

#[derive(Clone, Copy)]
pub enum Action {
    Toggle,
    Pause,
    Maximize,
    Stop,
}
thread_local! {
    static REQUEST:Cell<Option<Action>>=const{Cell::new(None)};
    static UI:RefCell<Option<Context>>=const{RefCell::new(None)};
    static DIGIT:Cell<u8>=const{Cell::new(5)};
}
fn wake() {
    UI.with_borrow(|ctx| {
        if let Some(ctx) = ctx {
            ctx.request_repaint()
        }
    });
}
pub fn request(action: Action) {
    REQUEST.set(Some(action));
    wake();
}
pub fn take() -> Option<Action> {
    REQUEST.take()
}

fn digit(elapsed: Duration) -> Option<u8> {
    (elapsed < Duration::from_millis(5350)).then(|| 5u8.saturating_sub(elapsed.as_secs() as u8))
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_HOTKEY => {
                request(match w {
                    1 => Action::Toggle,
                    3 => Action::Pause,
                    4 => Action::Maximize,
                    _ => Action::Stop,
                });
                0
            }
            WM_TIMER => {
                wake();
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_LBUTTONDOWN => {
                request(Action::Stop);
                0
            }
            WM_PAINT => {
                let mut ps = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut rect = std::mem::zeroed();
                GetClientRect(hwnd, &mut rect);
                let size = rect.right;
                let brush = CreateSolidBrush(0x00d2415e);
                FillRect(dc, &rect, brush);
                DeleteObject(brush);
                SetTextColor(dc, 0xffffff);
                SetBkMode(dc, TRANSPARENT as i32);
                for (text, height, top, bottom) in [
                    (DIGIT.get().to_string(), size * 3 / 4, 0, size * 84 / 100),
                    (
                        "Click to cancel".to_owned(),
                        size / 17,
                        size * 76 / 100,
                        size * 92 / 100,
                    ),
                ] {
                    let font = CreateFontW(
                        -height,
                        0,
                        0,
                        0,
                        700,
                        0,
                        0,
                        0,
                        1,
                        0,
                        0,
                        4,
                        0,
                        w!("Segoe UI"),
                    );
                    let old = SelectObject(dc, font);
                    rect.top = top;
                    rect.bottom = bottom;
                    let chars: Vec<_> = text.encode_utf16().collect();
                    DrawTextW(
                        dc,
                        chars.as_ptr(),
                        chars.len() as i32,
                        &mut rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                    SelectObject(dc, old);
                    DeleteObject(font);
                }
                EndPaint(hwnd, &ps);
                0
            }
            WM_CLOSE => 0,
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// A non-activating window owns the shortcuts even while eframe is minimized.
#[derive(Default)]
pub struct Controls {
    hwnd: HWND,
    pub hot: bool,
    shortcuts: [Option<bool>; 2],
    start: Option<Instant>,
}
impl Controls {
    pub fn new(ctx: &Context) -> Self {
        UI.with_borrow_mut(|slot| *slot = Some(ctx.clone()));
        unsafe {
            let instance = GetModuleHandleW(null_mut());
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                lpszClassName: w!("CastCueControls"),
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
                ..std::mem::zeroed()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                class.lpszClassName,
                w!("CastCue countdown"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            );
            if hwnd.is_null() {
                return Self::default();
            }
            let mods = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
            let hot = RegisterHotKey(hwnd, 1, mods, VK_S as u32) != 0;
            RegisterHotKey(hwnd, 2, mods, VK_F8 as u32);
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            Self {
                hwnd,
                hot,
                shortcuts: [None; 2],
                start: None,
            }
        }
    }
    // Reserve the extra shortcuts only while the action is available.
    pub fn shortcuts(&mut self, recording: bool, editing: bool) {
        if self.hwnd.is_null() {
            return;
        }
        for (i, (enabled, key)) in [(recording, VK_P), (editing, VK_M)].into_iter().enumerate() {
            let id = 3 + i as i32;
            match (enabled, self.shortcuts[i]) {
                (true, None) => {
                    self.shortcuts[i] = Some(unsafe {
                        RegisterHotKey(
                            self.hwnd,
                            id,
                            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                            key as u32,
                        ) != 0
                    })
                }
                (false, Some(registered)) => {
                    if registered {
                        unsafe {
                            UnregisterHotKey(self.hwnd, id);
                        }
                    }
                    self.shortcuts[i] = None;
                }
                _ => {}
            }
        }
    }
    pub fn pause_hot(&self) -> bool {
        self.shortcuts[0] == Some(true)
    }
    pub fn maximize_hot(&self) -> bool {
        self.shortcuts[1] == Some(true)
    }
    pub fn active(&self) -> bool {
        self.start.is_some()
    }
    pub fn begin(&mut self, a: Area) -> bool {
        if self.hwnd.is_null() {
            return false;
        }
        let screen = Area::screen();
        let size = (screen.h * 2 / 5).min(screen.w).min(screen.h).min(640);
        let x = (a.x + (a.w - size) / 2).clamp(0, screen.w - size);
        let y = (a.y + (a.h - size) / 2).clamp(0, screen.h - size);
        DIGIT.set(5);
        unsafe {
            let circle = CreateEllipticRgn(0, 0, size, size);
            if SetWindowRgn(self.hwnd, circle, 0) == 0 {
                DeleteObject(circle);
            }
            if SetTimer(self.hwnd, 1, 50, None) == 0 {
                return false;
            }
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                size,
                size,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.hwnd, null_mut(), 0);
        }
        self.start = Some(Instant::now());
        true
    }
    pub fn cancel(&mut self) {
        self.start = None;
        unsafe {
            KillTimer(self.hwnd, 1);
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
    pub fn ready(&mut self) -> bool {
        let Some(start) = self.start else {
            return false;
        };
        if let Some(n) = digit(start.elapsed()) {
            if DIGIT.replace(n) != n {
                unsafe {
                    InvalidateRect(self.hwnd, null_mut(), 0);
                }
            }
            false
        } else {
            self.cancel();
            true
        }
    }
}
impl Drop for Controls {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                UnregisterHotKey(self.hwnd, 1);
                UnregisterHotKey(self.hwnd, 2);
                UnregisterHotKey(self.hwnd, 3);
                UnregisterHotKey(self.hwnd, 4);
                DestroyWindow(self.hwnd);
            }
        }
        UI.with_borrow_mut(|slot| *slot = None);
    }
}
#[test]
fn countdown_includes_zero() {
    for i in 0..=5 {
        assert_eq!(digit(Duration::from_secs(i)), Some(5 - i as u8));
    }
    assert_eq!(digit(Duration::from_millis(5349)), Some(0));
    assert_eq!(digit(Duration::from_millis(5350)), None);
}
