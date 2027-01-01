use crate::capture::Area;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, ptr::null_mut};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

pub fn exclude(app: &eframe::CreationContext<'_>) -> bool {
    let Ok(handle) = app.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(win) = handle.as_raw() else {
        return false;
    };
    unsafe { SetWindowDisplayAffinity(win.hwnd.get() as HWND, WDA_EXCLUDEFROMCAPTURE) != 0 }
}

const PAD: i32 = 36;
const EDGE: i32 = 7;
const CLASS: *const u16 = w!("CastCueAreaFrame");
#[derive(Clone, Copy)]
struct Drag {
    area: Area,
    start: POINT,
    dx: i32,
    dy: i32,
}
impl Drag {
    fn at(self, pt: POINT, screen: Area) -> Area {
        let mut a = self.area;
        let x = pt.x - self.start.x;
        let y = pt.y - self.start.y;
        if self.dx == 0 && self.dy == 0 {
            a.x = (a.x + x).clamp(0, (screen.w - a.w).max(0));
            a.y = (a.y + y).clamp(0, (screen.h - a.h).max(0));
            // The move tab is outside the frame. Snap the last few pixels
            // when the pointer reaches the monitor edge before the tab does.
            if pt.y <= 4 && y < 0 {
                a.y = 0;
            } else if pt.y >= screen.h - 5 && y > 0 {
                a.y = (screen.h - a.h).max(0);
            }
        }
        if self.dx < 0 {
            let right = a.x + a.w;
            a.w = ((a.w - x) & !1).clamp(64, right & !1);
            a.x = right - a.w;
        } else if self.dx > 0 {
            a.w = ((a.w + x) & !1).clamp(64, ((screen.w - a.x) & !1).max(64));
        }
        if self.dy < 0 {
            let bottom = a.y + a.h;
            a.h = ((a.h - y) & !1).clamp(64, bottom & !1);
            a.y = bottom - a.h;
        } else if self.dy > 0 {
            a.h = ((a.h + y) & !1).clamp(64, ((screen.h - a.y) & !1).max(64));
        }
        a
    }
}
// The frame shares the main UI thread. Copy state before calling Win32 because
// painting, changing capture and moving a window can dispatch nested messages.
thread_local! {
 static STATE:Cell<Option<(Area,bool)>>=const{Cell::new(None)};
 static DRAG:Cell<Option<Drag>>=const{Cell::new(None)};
}
fn tab(a: Area) -> RECT {
    let center = PAD + a.w / 2;
    let half = (a.w / 2 + EDGE).min(93);
    let top = if a.y >= PAD {
        1
    } else if a.y + a.h + PAD <= Area::screen().h {
        PAD + a.h + EDGE - 1
    } else {
        PAD + EDGE
    };
    RECT {
        left: center - half,
        right: center + half,
        top,
        bottom: top + 29,
    }
}
fn hit(a: Area, pt: POINT) -> Drag {
    let x = pt.x - a.x;
    let y = pt.y - a.y;
    let t = tab(a);
    let label = (t.left..t.right).contains(&(x + PAD)) && (t.top..t.bottom).contains(&(y + PAD));
    let side = |v, n| {
        if label {
            0
        } else if v < 16 {
            -1
        } else if v >= n - 16 {
            1
        } else {
            0
        }
    };
    Drag {
        area: a,
        start: pt,
        dx: side(x, a.w),
        dy: side(y, a.h),
    }
}
fn position(hwnd: HWND, a: Area, locked: bool) {
    STATE.set(Some((a, locked)));
    let t = tab(a);
    unsafe {
        // A real hole lets mouse input reach other processes, even on the same desktop.
        let ring = CreateRectRgn(PAD - EDGE, PAD - EDGE, PAD + a.w + EDGE, PAD + a.h + EDGE);
        let hole = CreateRectRgn(PAD + 2, PAD + 2, PAD + a.w - 2, PAD + a.h - 2);
        CombineRgn(ring, ring, hole, RGN_DIFF);
        DeleteObject(hole);
        let badge = CreateRoundRectRgn(t.left, t.top, t.right + 1, t.bottom + 1, 12, 12);
        CombineRgn(ring, ring, badge, RGN_OR);
        DeleteObject(badge);
        if SetWindowRgn(hwnd, ring, 0) == 0 {
            DeleteObject(ring);
        }
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            a.x - PAD,
            a.y - PAD,
            a.w + 2 * PAD,
            a.h + 2 * PAD,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        InvalidateRect(hwnd, null_mut(), 0);
    }
}
fn paint(hwnd: HWND, a: Area, locked: bool) {
    unsafe {
        let mut ps = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let brush = CreateSolidBrush(if locked { 0x004d35cf } else { 0x00d2415e });
        FillRect(dc, &ps.rcPaint, brush);
        DeleteObject(brush);
        let white = GetStockObject(WHITE_BRUSH) as HBRUSH;
        let inner = RECT {
            left: PAD + 1,
            top: PAD + 1,
            right: PAD + a.w - 1,
            bottom: PAD + a.h - 1,
        };
        FrameRect(dc, &inner, white);
        if !locked {
            for x in [PAD - 3, PAD + a.w / 2, PAD + a.w + 3] {
                for y in [PAD - 3, PAD + a.h / 2, PAD + a.h + 3] {
                    if x != PAD + a.w / 2 || y != PAD + a.h / 2 {
                        FillRect(
                            dc,
                            &RECT {
                                left: x - 3,
                                right: x + 3,
                                top: y - 3,
                                bottom: y + 3,
                            },
                            white,
                        );
                    }
                }
            }
        }
        let mut t = tab(a);
        let text: Vec<u16> = if locked {
            if a.w < 135 {
                "■  Stop".to_string()
            } else {
                "■   Stop recording".to_string()
            }
        } else {
            let prefix = if a.w < 135 { "" } else { "Move   " };
            format!("{prefix}{} × {}", a.w, a.h)
        }
        .encode_utf16()
        .collect();
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0xffffff);
        SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
        DrawTextW(
            dc,
            text.as_ptr(),
            text.len() as i32,
            &mut t,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        );
        EndPaint(hwnd, &ps);
    }
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if let Some((a, locked)) = STATE.get() {
            match msg {
                WM_PAINT => {
                    paint(hwnd, a, locked);
                    return 0;
                }
                WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
                WM_SETCURSOR | WM_LBUTTONDOWN if locked => {
                    let mut point = POINT { x: 0, y: 0 };
                    if GetCursorPos(&mut point) != 0 {
                        let t = tab(a);
                        if (t.left..t.right).contains(&(point.x - a.x + PAD))
                            && (t.top..t.bottom).contains(&(point.y - a.y + PAD))
                        {
                            if msg == WM_LBUTTONDOWN {
                                crate::controls::request(crate::controls::Action::Stop);
                            } else {
                                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                            }
                            return 1;
                        }
                    }
                    return DefWindowProcW(hwnd, msg, w, l);
                }
                WM_SETCURSOR | WM_LBUTTONDOWN | WM_MOUSEMOVE if !locked => {
                    let mut point = POINT { x: 0, y: 0 };
                    if GetCursorPos(&mut point) == 0 {
                        return 0;
                    }
                    let d = DRAG.get().unwrap_or_else(|| hit(a, point));
                    if msg == WM_SETCURSOR {
                        let cursor = match (d.dx, d.dy) {
                            (0, 0) => IDC_SIZEALL,
                            (0, _) => IDC_SIZENS,
                            (_, 0) => IDC_SIZEWE,
                            (x, y) if x == y => IDC_SIZENWSE,
                            _ => IDC_SIZENESW,
                        };
                        SetCursor(LoadCursorW(null_mut(), cursor));
                        return 1;
                    }
                    if msg == WM_LBUTTONDOWN {
                        DRAG.set(Some(d));
                        SetCapture(hwnd);
                    } else if DRAG.get().is_some() {
                        let next = d.at(point, Area::screen());
                        if next != a {
                            position(hwnd, next, false);
                        }
                    }
                    return 0;
                }
                WM_LBUTTONUP => {
                    DRAG.set(None);
                    ReleaseCapture();
                    return 0;
                }
                WM_CAPTURECHANGED => DRAG.set(None),
                WM_CLOSE => return 0,
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}
pub struct Border {
    hwnd: HWND,
    pub excluded: bool,
}
impl Border {
    pub fn new(area: Area, locked: bool) -> Option<Self> {
        unsafe {
            let instance = GetModuleHandleW(null_mut());
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                lpszClassName: CLASS,
                ..std::mem::zeroed()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                CLASS,
                w!("CastCue selection"),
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
                return None;
            }
            let excluded = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0;
            position(hwnd, area, locked);
            Some(Self { hwnd, excluded })
        }
    }
    pub fn sync(&self, locked: bool) -> Area {
        let (mut area, old) = STATE.get().unwrap();
        let screen = Area::screen();
        let outside = !locked && (area.x + area.w > screen.w || area.y + area.h > screen.h);
        if outside && screen.w >= 64 && screen.h >= 64 {
            area.w = area.w.min(screen.w);
            area.h = area.h.min(screen.h);
            area.x = area.x.min(screen.w - area.w);
            area.y = area.y.min(screen.h - area.h);
        }
        if old != locked || outside {
            DRAG.set(None);
            position(self.hwnd, area, locked);
        }
        area
    }
}
impl Drop for Border {
    fn drop(&mut self) {
        DRAG.set(None);
        STATE.set(None);
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Area = Area {
        x: 0,
        y: 0,
        w: 1920,
        h: 1080,
    };
    const AREA: Area = Area {
        x: 301,
        y: 203,
        w: 640,
        h: 460,
    };

    #[test]
    fn move_tab_can_reach_every_edge() {
        let d = Drag {
            area: AREA,
            start: POINT { x: 620, y: 183 },
            dx: 0,
            dy: 0,
        };
        assert_eq!(
            d.at(POINT { x: 0, y: 0 }, SCREEN),
            Area { x: 0, y: 0, ..AREA }
        );
        let bottom = Drag {
            start: POINT { x: 620, y: 680 },
            ..d
        };
        assert_eq!(
            bottom.at(POINT { x: 1919, y: 1079 }, SCREEN),
            Area {
                x: 1280,
                y: 620,
                ..AREA
            }
        );
    }

    #[test]
    fn resizing_keeps_opposite_edges_and_even_dimensions() {
        for dx in -1..=1 {
            for dy in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let d = Drag {
                    area: AREA,
                    start: POINT { x: 590, y: 410 },
                    dx,
                    dy,
                };
                for x in [0, 359, 592, 1919] {
                    for y in [0, 200, 412, 1079] {
                        let a = d.at(POINT { x, y }, SCREEN);
                        assert!(a.w >= 64 && a.h >= 64 && (a.w | a.h) & 1 == 0);
                        assert!(
                            a.x >= 0 && a.y >= 0 && a.x + a.w <= SCREEN.w && a.y + a.h <= SCREEN.h
                        );
                        if dx <= 0 {
                            assert_eq!(a.x + a.w, AREA.x + AREA.w);
                        }
                        if dx >= 0 {
                            assert_eq!(a.x, AREA.x);
                        }
                        if dy <= 0 {
                            assert_eq!(a.y + a.h, AREA.y + AREA.h);
                        }
                        if dy >= 0 {
                            assert_eq!(a.y, AREA.y);
                        }
                    }
                }
            }
        }
    }
}
