// 펜 색·굵기 선택 팝업 모듈
// 여닫는 방식은 투명도 슬라이더 팝업(window_opacity)과 같다. 고르면 바로 적용되고 바깥 클릭·Esc·Enter로 닫는다.

use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::DwmSetWindowAttribute,
            Gdi::*,
            GdiPlus::{
                GdipCreateFromHDC, GdipDeleteGraphics, GdipSetSmoothingMode, GpGraphics,
                SmoothingModeAntiAlias, Status,
            },
        },
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount},
        UI::Input::KeyboardAndMouse::SetFocus,
        UI::WindowsAndMessaging::*,
    },
};

use crate::editor_window::{self, centered_square, fill_round_rect, px, rgb, stroke_round_rect};
use crate::window_opacity::{
    popup_position, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL, REOPEN_GUARD_MS,
};

const POPUP_CLASS: PCWSTR = w!("k2g_pen_popup");
// 팝업 치수 (96 DPI 기준)
const CELL: i32 = 30;
const PAD: i32 = 6;
const SWATCH: i32 = 18;

const COLORS: [COLORREF; 6] = [
    rgb(0x000000),
    rgb(0xE03131),
    rgb(0x1971C2),
    rgb(0x2F9E44),
    rgb(0xF08C00),
    rgb(0x9C36B5),
];
/// 굵기 (96 DPI 기준 px)
const WIDTHS: [u8; 4] = [2, 4, 8, 14];

/// 색이나 굵기를 고를 때마다 (색, 굵기)로 호출된다.
pub type OnChange = unsafe fn(COLORREF, u8);

struct Popup {
    hwnd: HWND,
    color: COLORREF,
    width: u8,
    on_change: OnChange,
}

static mut G_POPUP: Option<Popup> = None;
static mut G_LAST_CLOSE_TICK: u32 = 0;

#[derive(Clone, Copy)]
enum Item {
    Color(COLORREF),
    Width(u8),
}

/// 윗줄은 색, 아랫줄은 굵기
unsafe fn items() -> Vec<(Item, RECT)> {
    let cell = |col: usize, row: i32| {
        let (x, y) = (px(PAD) + px(CELL) * col as i32, px(PAD) + px(CELL) * row);
        RECT { left: x, top: y, right: x + px(CELL), bottom: y + px(CELL) }
    };
    let colors = COLORS.iter().enumerate().map(|(i, &c)| (Item::Color(c), cell(i, 0)));
    let widths = WIDTHS.iter().enumerate().map(|(i, &w)| (Item::Width(w), cell(i, 1)));
    colors.chain(widths).collect()
}

/// 버튼(`anchor`, 화면 좌표) 아래에 팝업을 연다. 이미 열려 있으면 닫는다.
pub unsafe fn toggle(owner: HWND, anchor: RECT, color: COLORREF, width: u8, on_change: OnChange) {
    if G_POPUP.is_some() {
        close();
        return;
    }
    if GetTickCount().wrapping_sub(G_LAST_CLOSE_TICK) < REOPEN_GUARD_MS {
        return;
    }
    let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
    register_class(hinstance);

    // 테두리(WS_BORDER) 1px씩 포함
    let w = px(PAD) * 2 + px(CELL) * COLORS.len() as i32 + 2;
    let h = px(PAD) * 2 + px(CELL) * 2 + 2;
    // popup_position은 오른쪽 끝을 맞추므로, 상단바 왼쪽에 있는 이 버튼은 왼쪽 끝이 맞도록 넓혀 넘긴다
    let (x, y) = popup_position(RECT { right: anchor.left + w, ..anchor }, w, h);
    // owner(메인 창)가 항상 위면 팝업도 그 위에 떠야 한다
    let owner_ex = GetWindowLongW(owner, GWL_EXSTYLE) as u32;
    let ex = WS_EX_TOOLWINDOW | WINDOW_EX_STYLE(owner_ex & WS_EX_TOPMOST.0);
    let style = WS_POPUP | WS_BORDER;
    let Ok(hwnd) =
        CreateWindowExW(ex, POPUP_CLASS, None, style, x, y, w, h, owner, None, hinstance, None)
    else {
        return;
    };
    let corner = DWMWCP_ROUNDSMALL;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner as *const i32 as *const core::ffi::c_void,
        std::mem::size_of::<i32>() as u32,
    );
    G_POPUP = Some(Popup { hwnd, color, width, on_change });
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetFocus(hwnd);
}

unsafe fn close() {
    if let Some(popup) = G_POPUP.take() {
        G_LAST_CLOSE_TICK = GetTickCount();
        let _ = DestroyWindow(popup.hwnd);
    }
}

unsafe fn register_class(hinstance: HINSTANCE) {
    static mut REGISTERED: bool = false;
    if REGISTERED {
        return;
    }
    let wc = WNDCLASSW {
        lpfnWndProc: Some(popup_wnd_proc),
        hInstance: hinstance,
        lpszClassName: POPUP_CLASS,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    };
    RegisterClassW(&wc);
    REGISTERED = true;
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    FillRect(hdc, &client, editor_window::editor_bg_brush());
    let theme = editor_window::theme();
    let mut g: *mut GpGraphics = std::ptr::null_mut();
    if let Some(popup) = G_POPUP.as_ref() {
        if GdipCreateFromHDC(hdc, &mut g) == Status(0) {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            for (item, r) in items() {
                let (size, color, selected) = match item {
                    Item::Color(c) => (px(SWATCH), c, c == popup.color),
                    Item::Width(w) => (px(w as i32), theme.text, w == popup.width),
                };
                let dot = centered_square(r, size);
                fill_round_rect(g, dot, size as f32 / 2.0, color);
                if matches!(item, Item::Color(_)) {
                    // 다크 모드에서 검은색 견본이 배경에 묻히지 않게
                    stroke_round_rect(g, dot, size as f32 / 2.0, theme.badge_border);
                }
                if selected {
                    stroke_round_rect(g, centered_square(r, px(CELL - 4)), px(6) as f32, theme.accent);
                }
            }
            GdipDeleteGraphics(g);
        }
    }
    let _ = EndPaint(hwnd, &ps);
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const VK_RETURN_RAW: usize = 0x0D;
    const VK_ESCAPE_RAW: usize = 0x1B;
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_LBUTTONDOWN => {
            let pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let hit = items().into_iter().find(|(_, r)| PtInRect(r, pt).as_bool());
            if let (Some((item, _)), Some(popup)) = (hit, G_POPUP.as_mut()) {
                match item {
                    Item::Color(c) => popup.color = c,
                    Item::Width(w) => popup.width = w,
                }
                let (color, width, on_change) = (popup.color, popup.width, popup.on_change);
                let _ = InvalidateRect(hwnd, None, false);
                on_change(color, width);
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == VK_RETURN_RAW || wparam.0 == VK_ESCAPE_RAW => {
            close();
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // 바깥을 누르면 닫는다 (WM_ACTIVATE 안에서 바로 파괴하지 않는다)
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            close();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
