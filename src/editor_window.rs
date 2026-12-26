// 에디터 창 생성 및 리사이즈/스크롤 관리 모듈
// 상단바(한/A 세그먼트·Wrap·번역 렌즈·투명도·항상 위)·행 번호 거터·EDIT 컨트롤, 라이트/다크 팔레트, DPI 배율

use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Gdi::*,
            GdiPlus::{
                FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC,
                GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush,
                GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDrawPath, GdipFillPath,
                GdipSetSmoothingMode, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput,
                GpBrush, GpGraphics, GpPath, GpPen, GpSolidFill, SmoothingModeAntiAlias, Status,
                UnitPixel,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::Controls::{
            InitCommonControlsEx, SetWindowTheme, ICC_BAR_CLASSES, INITCOMMONCONTROLSEX,
            TTF_SUBCLASS, TTM_ADDTOOLW, TTM_NEWTOOLRECTW, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP,
            TTS_NOPREFIX, TTTOOLINFOW,
        },
        UI::Input::KeyboardAndMouse::{
            GetFocus, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
        },
        UI::WindowsAndMessaging::*,
    },
};

use crate::app_info;
use crate::canvas_window::Tool;
use crate::config_store::{self, AppConfig};
use crate::input_controller::TextBuffer;

pub const IDC_ALWAYS_ON_TOP_CHECK: u32 = 2001;
pub const IDC_MODE_HAN: u32 = 2002;
pub const IDC_MODE_ENG: u32 = 2003;
pub const IDC_WORD_WRAP_CHECK: u32 = 2004;
pub const IDC_GUTTER_LINE: u32 = 2005;
pub const IDC_OPACITY_BUTTON: u32 = 2006;
pub const IDC_SHOW_TABS: u32 = 2007;
pub const IDC_SHOW_NEWLINES: u32 = 2008;
pub const IDC_DRAW_MODE: u32 = 2009;
pub const IDC_PEN: u32 = 2010;
pub const IDC_ERASER: u32 = 2011;
pub const IDC_PEN_STYLE: u32 = 2012;
pub const IDC_COPY_IMAGE: u32 = 2013;
pub const IDC_SAVE_IMAGE: u32 = 2014;
// 커서 상수 IDC_HAND와 겹치지 않게 이름을 달리한다
pub const IDC_HAND_TOOL: u32 = 2015;
pub const IDC_LENS: u32 = 2016;
pub const IDC_CLOSE: u32 = 2017;

// ---------- DPI 배율 (치수는 모두 96 DPI 기준 값) ----------

const TOOLBAR_HEIGHT: i32 = 32;
// 창 맨 위에서 크기 조절로 쓰는 두께
const TOP_RESIZE_BAND: i32 = 4;
const GUTTER_WIDTH: i32 = 44;
// 에디터 첫 행이 상단바 구분선에 붙지 않도록 주는 내부 여백
const EDITOR_PADDING_TOP: i32 = 6;
const EDITOR_PADDING_LEFT: i32 = 4;

static mut G_DPI: u32 = 96;

pub unsafe fn set_dpi(dpi: u32) {
    G_DPI = dpi.max(96 / 2);
}

pub unsafe fn dpi() -> u32 {
    G_DPI
}

/// 96 DPI 기준 px을 현재 DPI로 환산한다.
pub unsafe fn px(v: i32) -> i32 {
    (v * G_DPI as i32 + 48) / 96
}

pub unsafe fn toolbar_height() -> i32 {
    px(TOOLBAR_HEIGHT)
}

pub unsafe fn top_resize_band() -> i32 {
    px(TOP_RESIZE_BAND)
}

pub unsafe fn gutter_width() -> i32 {
    px(GUTTER_WIDTH)
}

/// 상단바 컨트롤이 겹치지 않는 최소 클라이언트 폭 (배지는 숨겨진 상태 기준).
pub unsafe fn min_client_width() -> i32 {
    // 한/A 세그먼트 + 버튼 7개(탭·개행·Wrap·번역·그림판·투명도·항상 위)
    let text_mode = TB_LEFT + SEG_CELL_W * 2 + DRAG_GAP + (BTN_W + BTN_GAP) * 6 + BTN_W + TB_RIGHT;
    // 왼쪽 그리기 버튼 6개 + 오른쪽 공용 버튼 3개(그림판·투명도·항상 위)
    let drawing_mode = TB_LEFT + (BTN_W + BTN_GAP) * 6 + DRAG_GAP + (BTN_W + BTN_GAP) * 2 + BTN_W + TB_RIGHT;
    px(text_mode.max(drawing_mode))
}

/// 에디터·상단바가 쓸 수 있는 최소 클라이언트 높이.
pub unsafe fn min_client_height() -> i32 {
    toolbar_height() + px(120)
}

// EditControl 메시지 상수 (windows 크레이트 미노출)
const EM_GETSEL_RAW: u32 = 0x00B0;
const EM_GETRECT: u32 = 0x00B2;
const EM_SETRECT: u32 = 0x00B3;
const EM_GETLINECOUNT: u32 = 0x00BA;
const EM_LINEINDEX: u32 = 0x00BB;
const EM_GETFIRSTVISIBLELINE: u32 = 0x00CE;
const EM_SETSEL_RAW: u32 = 0x00B1;
const EM_REPLACESEL_RAW: u32 = 0x00C2;
const EM_SETLIMITTEXT_RAW: u32 = 0x00C5;
const EM_SETTABSTOPS_RAW: u32 = 0x00CB;

// 탭 한 칸의 너비 (공백 몇 개 분량)
const TAB_WIDTH_SPACES: i32 = 4;

/// 실제 EDIT 컨트롤을 입력 컨트롤러의 TextBuffer로 감싼다.
pub struct EditBuffer(pub HWND);

impl TextBuffer for EditBuffer {
    fn text_utf16(&self) -> Vec<u16> {
        unsafe {
            let len = GetWindowTextLengthW(self.0) as usize;
            let mut buf: Vec<u16> = vec![0u16; len + 1];
            let copied = GetWindowTextW(self.0, &mut buf) as usize;
            buf.truncate(copied.min(len));
            buf
        }
    }

    fn selection(&self) -> (u32, u32) {
        let mut start = 0u32;
        let mut end = 0u32;
        unsafe {
            SendMessageW(
                self.0,
                EM_GETSEL_RAW,
                WPARAM(&mut start as *mut _ as usize),
                LPARAM(&mut end as *mut _ as isize),
            );
        }
        (start, end)
    }

    fn set_selection(&mut self, start: u32, end: u32) {
        unsafe {
            SendMessageW(self.0, EM_SETSEL_RAW, WPARAM(start as usize), LPARAM(end as isize));
        }
    }

    fn replace_selection(&mut self, text: &str) {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            SendMessageW(
                self.0,
                EM_REPLACESEL_RAW,
                WPARAM(1),
                LPARAM(wide.as_ptr() as isize),
            );
        }
    }

    /// EM_GETSEL은 (작은 쪽, 큰 쪽)만 알려 주므로, 화면 캐럿 위치와 더 가까운 끝을 캐럿으로 본다.
    /// 포커스가 없으면(캐럿 없음) 끝 쪽을 캐럿으로 본다.
    fn caret(&self) -> u32 {
        let (start, end) = self.selection();
        if start == end {
            return end;
        }
        unsafe {
            let mut pt = POINT::default();
            if GetFocus() != self.0 || GetCaretPos(&mut pt).is_err() {
                return end;
            }
            let dist = |index: u32| {
                pos_from_char(self.0, index as usize)
                    .map_or(i32::MAX, |(x, y)| (x - pt.x).abs() + (y - pt.y).abs())
            };
            if dist(start) < dist(end) {
                start
            } else {
                end
            }
        }
    }

    fn scroll_caret(&mut self) {
        const EM_SCROLLCARET: u32 = 0x00B7;
        unsafe {
            SendMessageW(self.0, EM_SCROLLCARET, WPARAM(0), LPARAM(0));
        }
    }
}

// 거터가 참조하는 에디터 핸들 (단일 인스턴스 앱이므로 모듈 전역으로 관리)
static mut G_GUTTER_HWND: HWND = HWND(0 as _);
static mut G_GUTTER_EDIT: HWND = HWND(0 as _);
// 거터에서 마지막으로 클릭한 시각행 (IDC_GUTTER_LINE 처리 시 사용)
static mut G_GUTTER_CLICK_LINE: i32 = -1;

// ---------- 색상 테마 ----------

pub const fn rgb(hex: u32) -> COLORREF {
    // 0xRRGGBB → COLORREF(0x00BBGGRR)
    COLORREF(((hex & 0xFF) << 16) | (hex & 0xFF00) | ((hex >> 16) & 0xFF))
}

fn blend(a: COLORREF, b: COLORREF, t: f32) -> COLORREF {
    let ch = |shift: u32| {
        let x = ((a.0 >> shift) & 0xFF) as f32;
        let y = ((b.0 >> shift) & 0xFF) as f32;
        ((x * t + y * (1.0 - t)).round() as u32) << shift
    };
    COLORREF(ch(0) | ch(8) | ch(16))
}

pub fn argb(c: COLORREF) -> u32 {
    let r = c.0 & 0xFF;
    let g = (c.0 >> 8) & 0xFF;
    let b = (c.0 >> 16) & 0xFF;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

pub struct Theme {
    pub dark: bool,
    pub text: COLORREF,
    text_secondary: COLORREF,
    pub line_number: COLORREF,
    pub line_number_current: COLORREF,
    pub editor_bg: COLORREF,
    pub accent: COLORREF,
    on_accent: COLORREF,
    accent_soft: COLORREF,
    accent_soft_hover: COLORREF,
    segment_bg: COLORREF,
    hover: COLORREF,
    pressed: COLORREF,
    pub badge_border: COLORREF,
    gutter_brush: HBRUSH,
    toolbar_brush: HBRUSH,
    editor_brush: HBRUSH,
    separator_brush: HBRUSH,
}

static mut G_THEME: Option<Theme> = None;

fn resolve_color(value: Option<&str>, fallback: COLORREF) -> COLORREF {
    value
        .and_then(config_store::parse_hex_color)
        .map(COLORREF)
        .unwrap_or(fallback)
}

/// 설정 색상(라이트: colors, 다크: colors_dark)과 내장 팔레트로 테마를 (재)생성한다.
pub unsafe fn init_theme(cfg: &AppConfig, dark: bool, accent: COLORREF) {
    cleanup_theme();

    let (gutter, line_number, toolbar, editor) = if dark {
        let c = &cfg.colors_dark;
        (
            resolve_color(c.gutter_background.as_deref(), rgb(0x202020)),
            resolve_color(c.line_number.as_deref(), rgb(0x7A7A7A)),
            resolve_color(c.status_bar.as_deref(), rgb(0x202020)),
            resolve_color(c.editor_background.as_deref(), rgb(0x1C1C1C)),
        )
    } else {
        let c = &cfg.colors;
        (
            resolve_color(c.gutter_background.as_deref(), rgb(0xF3F3F3)),
            resolve_color(c.line_number.as_deref(), rgb(0x8A8A8A)),
            resolve_color(c.status_bar.as_deref(), rgb(0xF3F3F3)),
            resolve_color(c.editor_background.as_deref(), rgb(0xFFFFFF)),
        )
    };

    let (text, text_secondary, separator, segment_bg, hover, pressed, badge_border, on_accent) =
        if dark {
            (
                rgb(0xE6E6E6),
                rgb(0xA0A0A0),
                rgb(0x333333),
                blend(rgb(0xFFFFFF), toolbar, 0.06),
                blend(rgb(0xFFFFFF), toolbar, 0.08),
                blend(rgb(0xFFFFFF), toolbar, 0.04),
                rgb(0x4A4A4A),
                rgb(0x000000),
            )
        } else {
            (
                rgb(0x1A1A1A),
                rgb(0x5F5F5F),
                rgb(0xE0E0E0),
                blend(rgb(0x000000), toolbar, 0.05),
                blend(rgb(0x000000), toolbar, 0.06),
                blend(rgb(0x000000), toolbar, 0.10),
                rgb(0xC8C8C8),
                rgb(0xFFFFFF),
            )
        };

    G_THEME = Some(Theme {
        dark,
        text,
        text_secondary,
        line_number,
        line_number_current: accent,
        editor_bg: editor,
        accent,
        on_accent,
        accent_soft: blend(accent, toolbar, 0.18),
        accent_soft_hover: blend(accent, toolbar, 0.28),
        segment_bg,
        hover,
        pressed,
        badge_border,
        gutter_brush: CreateSolidBrush(gutter),
        toolbar_brush: CreateSolidBrush(toolbar),
        editor_brush: CreateSolidBrush(editor),
        separator_brush: CreateSolidBrush(separator),
    });
}

pub unsafe fn theme() -> &'static Theme {
    if G_THEME.is_none() {
        init_theme(&AppConfig::default(), false, rgb(0x005FB8));
    }
    G_THEME.as_ref().unwrap()
}

pub unsafe fn editor_bg_brush() -> HBRUSH {
    theme().editor_brush
}

pub unsafe fn cleanup_theme() {
    if let Some(t) = G_THEME.take() {
        let _ = DeleteObject(HGDIOBJ(t.gutter_brush.0));
        let _ = DeleteObject(HGDIOBJ(t.toolbar_brush.0));
        let _ = DeleteObject(HGDIOBJ(t.editor_brush.0));
        let _ = DeleteObject(HGDIOBJ(t.separator_brush.0));
    }
}

/// 스크롤바·툴팁 같은 공용 컨트롤의 테마를 라이트/다크에 맞춘다.
pub unsafe fn apply_control_theme(hwnd: HWND) {
    if hwnd == HWND(0 as _) {
        return;
    }
    let sub_app = if theme().dark { w!("DarkMode_Explorer") } else { w!("Explorer") };
    let _ = SetWindowTheme(hwnd, sub_app, PCWSTR::null());
}

pub struct EditorControls {
    pub hwnd_toolbar: HWND,
    pub hwnd_gutter: HWND,
    pub hwnd_edit: HWND,
}

// ---------- 상단바 ----------

const TOOLBAR_CLASS: PCWSTR = w!("k2g_toolbar");
const WM_MOUSELEAVE: u32 = 0x02A3;

// 상단바 치수 (96 DPI 기준)
const TB_MARGIN: i32 = 8;
const CTRL_H: i32 = 26;
const SEG_CELL_W: i32 = 34;
const SEG_RADIUS: f32 = 6.0;
const SEG_INSET: i32 = 2;
const BTN_W: i32 = 30;
const BTN_GAP: i32 = 4;
const BTN_RADIUS: f32 = 5.0;
const BADGE_H: i32 = 18;
const BADGE_PAD_X: i32 = 6;
const BADGE_RADIUS: f32 = 4.0;
const BADGE_GAP: i32 = 8;
const APP_ICON_SIZE: i32 = 16;
const CLOSE_GAP: i32 = 8;
// 앱 아이콘 오른쪽, 첫 버튼이 시작하는 자리
const TB_LEFT: i32 = TB_MARGIN + APP_ICON_SIZE + 8;
// 항상 위 버튼 오른쪽에 닫기 버튼과 여백이 차지하는 폭
const TB_RIGHT: i32 = CLOSE_GAP + BTN_W + TB_MARGIN;
// 왼쪽·오른쪽 버튼 사이에 창을 끌 수 있게 항상 남겨 두는 폭
const DRAG_GAP: i32 = 40;

const CLOSE_HOVER_BG: COLORREF = rgb(0xC42B1C);
const CLOSE_PRESSED_BG: COLORREF = rgb(0xB3271A);
const CLOSE_HOVER_TEXT: COLORREF = rgb(0xFFFFFF);

// Segoe Fluent Icons / Segoe MDL2 Assets 글리프
const GLYPH_WRAP: &str = "\u{E751}";
const GLYPH_PIN: &str = "\u{E718}";
const GLYPH_PINNED: &str = "\u{E840}";
const GLYPH_OPACITY: &str = "\u{E793}";
const GLYPH_DRAW: &str = "\u{E771}";
const GLYPH_PEN: &str = "\u{E76D}";
const GLYPH_ERASER: &str = "\u{E75C}";
const GLYPH_HAND: &str = "\u{F271}";
const GLYPH_COPY: &str = "\u{E8C8}";
const GLYPH_SAVE: &str = "\u{E74E}";
const GLYPH_LENS: &str = "\u{F2B7}";
const GLYPH_CLOSE: &str = "\u{E8BB}";
// 탭·개행 표시 기호 (상단바 버튼과 에디터 표시에 같이 쓴다, Segoe UI Symbol)
const MARK_TAB: &str = "→";
const MARK_NEWLINE: &str = "↵";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Han = 1,
    Eng,
    ModeBadge,
    Tabs,
    Newlines,
    Wrap,
    Draw,
    Opacity,
    Pin,
    Pen,
    Eraser,
    Hand,
    PenStyle,
    Copy,
    Save,
    Lens,
    Close,
}

const ALL_PARTS: [Part; 17] = [
    Part::Han,
    Part::Eng,
    Part::ModeBadge,
    Part::Tabs,
    Part::Newlines,
    Part::Wrap,
    Part::Draw,
    Part::Opacity,
    Part::Pin,
    Part::Pen,
    Part::Eraser,
    Part::Hand,
    Part::PenStyle,
    Part::Copy,
    Part::Save,
    Part::Lens,
    Part::Close,
];

struct ToolbarState {
    flags: ToolbarFlags,
    hover: Option<Part>,
    pressed: Option<Part>,
    tracking_leave: bool,
}

static mut G_TOOLBAR: ToolbarState = ToolbarState {
    flags: ToolbarFlags {
        han: true,
        tabs: false,
        newlines: false,
        wrap: true,
        topmost: false,
        transparency: 0,
        drawing: false,
        tool: Tool::Pen,
        pen_color: rgb(0x000000),
        pen_width: 1,
        lens: false,
    },
    hover: None,
    pressed: None,
    tracking_leave: false,
};
static mut G_TOOLBAR_HWND: HWND = HWND(0 as _);
// 상단바 왼쪽 끝의 앱 아이콘. main이 만들고 해제한다
static mut G_APP_ICON: HICON = HICON(0 as _);
static mut G_TOOLTIP_HWND: HWND = HWND(0 as _);

struct ToolbarFonts {
    mode: HFONT,
    icon: HFONT,
    close: HFONT,
    symbol: HFONT,
    badge: HFONT,
    mode_badge_w: i32,
    wrap_badge_w: i32,
}

static mut G_TB_FONTS: Option<ToolbarFonts> = None;
static mut G_GDIPLUS_TOKEN: usize = 0;

unsafe fn create_font(height_px: i32, weight: i32, face: PCWSTR) -> HFONT {
    CreateFontW(
        -height_px,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        face,
    )
}

/// Win11의 Segoe Fluent Icons, 없으면(Win10) Segoe MDL2 Assets
unsafe fn create_icon_font(hdc: HDC, height_px: i32) -> HFONT {
    let fluent = create_font(height_px, FW_NORMAL.0 as i32, w!("Segoe Fluent Icons"));
    let old = SelectObject(hdc, HGDIOBJ(fluent.0));
    let mut face = [0u16; 64];
    let n = GetTextFaceW(hdc, Some(&mut face)) as usize;
    SelectObject(hdc, old);
    if String::from_utf16_lossy(&face[..n.min(face.len())]).trim_end_matches('\0') == "Segoe Fluent Icons" {
        return fluent;
    }
    let _ = DeleteObject(HGDIOBJ(fluent.0));
    create_font(height_px, FW_NORMAL.0 as i32, w!("Segoe MDL2 Assets"))
}

unsafe fn text_width(hdc: HDC, font: HFONT, text: &str) -> i32 {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let old = SelectObject(hdc, HGDIOBJ(font.0));
    let mut size = SIZE::default();
    let _ = GetTextExtentPoint32W(hdc, &wide, &mut size);
    SelectObject(hdc, old);
    size.cx
}

unsafe fn delete_toolbar_fonts() {
    if let Some(f) = G_TB_FONTS.take() {
        let _ = DeleteObject(HGDIOBJ(f.mode.0));
        let _ = DeleteObject(HGDIOBJ(f.icon.0));
        let _ = DeleteObject(HGDIOBJ(f.close.0));
        let _ = DeleteObject(HGDIOBJ(f.symbol.0));
        let _ = DeleteObject(HGDIOBJ(f.badge.0));
    }
}

/// 현재 DPI로 상단바 폰트를 다시 만든다 (생성 시·WM_DPICHANGED).
pub unsafe fn refresh_toolbar_fonts() {
    delete_toolbar_fonts();
    let hdc = GetDC(None);
    let mode = create_font(px(14), FW_NORMAL.0 as i32, w!("Pretendard"));
    let icon = create_icon_font(hdc, px(16));
    let close = create_icon_font(hdc, px(10));
    let symbol = create_font(px(16), FW_NORMAL.0 as i32, MARK_FONT_FACE);
    let badge = create_font(px(12), FW_NORMAL.0 as i32, w!("Segoe UI"));
    let mode_badge_w = text_width(hdc, badge, app_info::SHORTCUT_TOGGLE_MODE) + px(BADGE_PAD_X) * 2;
    let wrap_badge_w = text_width(hdc, badge, app_info::SHORTCUT_WORD_WRAP) + px(BADGE_PAD_X) * 2;
    ReleaseDC(None, hdc);
    G_TB_FONTS = Some(ToolbarFonts { mode, icon, close, symbol, badge, mode_badge_w, wrap_badge_w });
    if G_TOOLBAR_HWND != HWND(0 as _) {
        update_tooltip_rects(G_TOOLBAR_HWND);
        let _ = InvalidateRect(G_TOOLBAR_HWND, None, false);
    }
}

/// 상단바에 그릴 앱 아이콘을 바꾼다. 이전 아이콘은 이 호출 뒤에 해제해도 된다.
pub unsafe fn set_app_icon(icon: HICON) {
    G_APP_ICON = icon;
    if G_TOOLBAR_HWND != HWND(0 as _) {
        let _ = InvalidateRect(G_TOOLBAR_HWND, None, false);
    }
}

struct ToolbarLayout {
    /// 그림판 모드면 글 입력용 버튼 대신 그리기 버튼을 보여 준다
    drawing: bool,
    app_icon: RECT,
    segment: RECT,
    han: RECT,
    eng: RECT,
    mode_badge: Option<RECT>,
    tabs: RECT,
    newlines: RECT,
    wrap: RECT,
    wrap_badge: Option<RECT>,
    lens: RECT,
    draw: RECT,
    opacity: RECT,
    pin: RECT,
    close: RECT,
    /// 펜·지우개·손·색/굵기·복사·저장
    tools: [RECT; 6],
}

impl ToolbarLayout {
    /// 현재 모드에서 보이지 않는 버튼은 None.
    fn rect(&self, part: Part) -> Option<RECT> {
        let common = matches!(part, Part::Draw | Part::Opacity | Part::Pin | Part::Close);
        let for_drawing = matches!(
            part,
            Part::Pen | Part::Eraser | Part::Hand | Part::PenStyle | Part::Copy | Part::Save
        );
        if !common && for_drawing != self.drawing {
            return None;
        }
        match part {
            Part::Han => Some(self.han),
            Part::Eng => Some(self.eng),
            Part::ModeBadge => self.mode_badge,
            Part::Tabs => Some(self.tabs),
            Part::Newlines => Some(self.newlines),
            Part::Wrap => Some(self.wrap),
            Part::Lens => Some(self.lens),
            Part::Draw => Some(self.draw),
            Part::Opacity => Some(self.opacity),
            Part::Pin => Some(self.pin),
            Part::Close => Some(self.close),
            Part::Pen => Some(self.tools[0]),
            Part::Eraser => Some(self.tools[1]),
            Part::Hand => Some(self.tools[2]),
            Part::PenStyle => Some(self.tools[3]),
            Part::Copy => Some(self.tools[4]),
            Part::Save => Some(self.tools[5]),
        }
    }
}

fn rect_xywh(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

unsafe fn toolbar_layout(width: i32) -> ToolbarLayout {
    let fonts = G_TB_FONTS.as_ref();
    let mode_badge_w = fonts.map_or(px(28), |f| f.mode_badge_w);
    let wrap_badge_w = fonts.map_or(px(44), |f| f.wrap_badge_w);

    let h = toolbar_height();
    let ctrl_h = px(CTRL_H);
    let y = (h - ctrl_h) / 2;
    let margin = px(TB_MARGIN);
    let left = px(TB_LEFT);
    let cell_w = px(SEG_CELL_W);
    let btn_w = px(BTN_W);
    let badge_h = px(BADGE_H);
    let badge_y = (h - badge_h) / 2;

    let segment = rect_xywh(left, y, cell_w * 2, ctrl_h);
    let wrap_full_w = btn_w + wrap_badge_w + px(4);
    // 배지까지 모두 들어갈 폭이 아니면 배지를 숨긴다
    let needed = left + cell_w * 2 + px(BADGE_GAP) + mode_badge_w + px(DRAG_GAP)
        + wrap_full_w + (px(BTN_GAP) + btn_w) * 6 + px(TB_RIGHT);
    let show_badges = width >= needed;

    let close = rect_xywh(width - margin - btn_w, y, btn_w, ctrl_h);
    let pin = rect_xywh(close.left - px(CLOSE_GAP) - btn_w, y, btn_w, ctrl_h);
    let wrap_w = if show_badges { wrap_full_w } else { btn_w };
    let opacity = rect_xywh(pin.left - px(BTN_GAP) - btn_w, y, btn_w, ctrl_h);
    let draw = rect_xywh(opacity.left - px(BTN_GAP) - btn_w, y, btn_w, ctrl_h);
    let lens = rect_xywh(draw.left - px(BTN_GAP) - btn_w, y, btn_w, ctrl_h);
    let wrap = rect_xywh(lens.left - px(BTN_GAP) - wrap_w, y, wrap_w, ctrl_h);
    let newlines = rect_xywh(wrap.left - px(BTN_GAP) - btn_w, y, btn_w, ctrl_h);
    let tabs = rect_xywh(newlines.left - px(BTN_GAP) - btn_w, y, btn_w, ctrl_h);

    let tool = |i: i32| rect_xywh(left + (btn_w + px(BTN_GAP)) * i, y, btn_w, ctrl_h);

    ToolbarLayout {
        drawing: G_TOOLBAR.flags.drawing,
        app_icon: rect_xywh(margin, (h - px(APP_ICON_SIZE)) / 2, px(APP_ICON_SIZE), px(APP_ICON_SIZE)),
        segment,
        han: rect_xywh(segment.left, y, cell_w, ctrl_h),
        eng: rect_xywh(segment.left + cell_w, y, cell_w, ctrl_h),
        mode_badge: show_badges
            .then(|| rect_xywh(segment.right + px(BADGE_GAP), badge_y, mode_badge_w, badge_h)),
        tabs,
        newlines,
        wrap,
        wrap_badge: show_badges
            .then(|| rect_xywh(wrap.left + btn_w - px(2), badge_y, wrap_badge_w, badge_h)),
        lens,
        draw,
        opacity,
        pin,
        close,
        tools: [tool(0), tool(1), tool(2), tool(3), tool(4), tool(5)],
    }
}

unsafe fn client_width(hwnd: HWND) -> i32 {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    rc.right
}

unsafe fn hit_test(hwnd: HWND, x: i32, y: i32) -> Option<Part> {
    let layout = toolbar_layout(client_width(hwnd));
    let pt = POINT { x, y };
    ALL_PARTS
        .into_iter()
        .find(|&p| layout.rect(p).is_some_and(|r| PtInRect(&r, pt).as_bool()))
}

/// 상단바 버튼들의 켜짐 상태
#[derive(Clone, Copy)]
pub struct ToolbarFlags {
    pub han: bool,
    pub tabs: bool,
    pub newlines: bool,
    pub wrap: bool,
    pub topmost: bool,
    pub transparency: u8,
    /// 그림판 모드
    pub drawing: bool,
    /// 그림판에서 고른 도구
    pub tool: Tool,
    pub pen_color: COLORREF,
    /// 펜 굵기 (96 DPI 기준 px)
    pub pen_width: u8,
    /// 번역 렌즈
    pub lens: bool,
}

/// 버튼들의 상태를 상단바에 반영한다.
pub unsafe fn toolbar_set_state(flags: ToolbarFlags) {
    let old = std::mem::replace(&mut G_TOOLBAR.flags, flags);
    if old.transparency != flags.transparency {
        update_tooltip_text(Part::Opacity);
    }
    if old.drawing != flags.drawing {
        update_tooltip_text(Part::Draw);
    }
    if G_TOOLBAR_HWND != HWND(0 as _) {
        if old.drawing != flags.drawing {
            // 보이는 버튼이 바뀌므로 툴팁 영역도 다시 맞춘다
            G_TOOLBAR.hover = None;
            update_tooltip_rects(G_TOOLBAR_HWND);
        }
        let _ = InvalidateRect(G_TOOLBAR_HWND, None, false);
    }
}

unsafe fn part_command(part: Part) -> u32 {
    match part {
        Part::Han => IDC_MODE_HAN,
        Part::Eng => IDC_MODE_ENG,
        Part::ModeBadge => {
            if G_TOOLBAR.flags.han {
                IDC_MODE_ENG
            } else {
                IDC_MODE_HAN
            }
        }
        Part::Tabs => IDC_SHOW_TABS,
        Part::Newlines => IDC_SHOW_NEWLINES,
        Part::Wrap => IDC_WORD_WRAP_CHECK,
        Part::Lens => IDC_LENS,
        Part::Draw => IDC_DRAW_MODE,
        Part::Opacity => IDC_OPACITY_BUTTON,
        Part::Pin => IDC_ALWAYS_ON_TOP_CHECK,
        Part::Close => IDC_CLOSE,
        Part::Pen => IDC_PEN,
        Part::Eraser => IDC_ERASER,
        Part::Hand => IDC_HAND_TOOL,
        Part::PenStyle => IDC_PEN_STYLE,
        Part::Copy => IDC_COPY_IMAGE,
        Part::Save => IDC_SAVE_IMAGE,
    }
}

unsafe fn register_toolbar_class(hinstance: HINSTANCE) {
    static mut REGISTERED: bool = false;
    if REGISTERED {
        return;
    }
    let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
    let _ = GdiplusStartup(&mut G_GDIPLUS_TOKEN, &input, std::ptr::null_mut());

    let wc = WNDCLASSW {
        lpfnWndProc: Some(toolbar_wnd_proc),
        hInstance: hinstance,
        lpszClassName: TOOLBAR_CLASS,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    };
    RegisterClassW(&wc);
    REGISTERED = true;
}

unsafe fn create_toolbar(parent: HWND, hinstance: HINSTANCE) -> HWND {
    register_toolbar_class(hinstance);
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        TOOLBAR_CLASS,
        None,
        WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
        0,
        0,
        1,
        toolbar_height(),
        parent,
        None,
        hinstance,
        None,
    )
    .unwrap_or(HWND(0 as _));
    G_TOOLBAR_HWND = hwnd;
    refresh_toolbar_fonts();
    create_toolbar_tooltips(parent, hwnd, hinstance);
    hwnd
}

unsafe extern "system" fn toolbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    match msg {
        WM_PAINT => {
            paint_toolbar(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => {
            // 버튼이 없는 곳과 맨 위 크기 조절 띠는 메인 창이 받아 이동·크기 조절로 처리한다
            let mut pt = POINT { x, y };
            let _ = ScreenToClient(hwnd, &mut pt);
            if pt.y < top_resize_band() || hit_test(hwnd, pt.x, pt.y).is_none() {
                return LRESULT(HTTRANSPARENT as isize);
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_SIZE => {
            update_tooltip_rects(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !G_TOOLBAR.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                G_TOOLBAR.tracking_leave = TrackMouseEvent(&mut tme).is_ok();
            }
            let hover = hit_test(hwnd, x, y);
            if hover != G_TOOLBAR.hover {
                G_TOOLBAR.hover = hover;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            G_TOOLBAR.tracking_leave = false;
            G_TOOLBAR.hover = None;
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            G_TOOLBAR.pressed = hit_test(hwnd, x, y);
            if G_TOOLBAR.pressed.is_some() {
                SetCapture(hwnd);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let pressed = G_TOOLBAR.pressed.take();
            let _ = ReleaseCapture();
            let _ = InvalidateRect(hwnd, None, false);
            if let Some(part) = pressed {
                if hit_test(hwnd, x, y) == Some(part) {
                    if part == Part::Close {
                        // 창이 숨으면 WM_MOUSELEAVE가 오지 않아 다시 열 때 빨갛게 남는다
                        G_TOOLBAR.hover = None;
                    }
                    let id = part_command(part);
                    let parent = GetParent(hwnd).unwrap_or_default();
                    SendMessageW(
                        parent,
                        WM_COMMAND,
                        WPARAM((BN_CLICKED as usize) << 16 | id as usize),
                        LPARAM(hwnd.0 as isize),
                    );
                }
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if G_TOOLBAR.pressed.take().is_some() {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// --- GDI+ 둥근 사각형 (안티앨리어싱) ---

pub unsafe fn fill_round_rect(g: *mut GpGraphics, r: RECT, radius: f32, color: COLORREF) {
    let mut path: *mut GpPath = std::ptr::null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != Status(0) {
        return;
    }
    add_round_rect(path, r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, radius);
    let mut brush: *mut GpSolidFill = std::ptr::null_mut();
    if GdipCreateSolidFill(argb(color), &mut brush) == Status(0) {
        GdipFillPath(g, brush as *mut GpBrush, path);
        GdipDeleteBrush(brush as *mut GpBrush);
    }
    GdipDeletePath(path);
}

pub unsafe fn stroke_round_rect(g: *mut GpGraphics, r: RECT, radius: f32, color: COLORREF) {
    let mut path: *mut GpPath = std::ptr::null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != Status(0) {
        return;
    }
    // 1px 선이 픽셀 경계에 맞도록 0.5px 안쪽으로
    add_round_rect(
        path,
        r.left as f32 + 0.5,
        r.top as f32 + 0.5,
        (r.right - r.left) as f32 - 1.0,
        (r.bottom - r.top) as f32 - 1.0,
        radius,
    );
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if GdipCreatePen1(argb(color), 1.0, UnitPixel, &mut pen) == Status(0) {
        GdipDrawPath(g, pen, path);
        GdipDeletePen(pen);
    }
    GdipDeletePath(path);
}

unsafe fn add_round_rect(path: *mut GpPath, x: f32, y: f32, w: f32, h: f32, radius: f32) {
    let d = (radius * 2.0).min(w).min(h);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
}

/// `r` 가운데에 놓인 한 변 `size`의 정사각형
pub fn centered_square(r: RECT, size: i32) -> RECT {
    rect_xywh((r.left + r.right - size) / 2, (r.top + r.bottom - size) / 2, size, size)
}

fn inset(r: RECT, d: i32) -> RECT {
    RECT { left: r.left + d, top: r.top + d, right: r.right - d, bottom: r.bottom - d }
}

unsafe fn draw_text_centered(hdc: HDC, font: HFONT, text: &str, mut r: RECT, color: COLORREF) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let old = SelectObject(hdc, HGDIOBJ(font.0));
    let _ = SetTextColor(hdc, color);
    DrawTextW(hdc, &mut wide, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(hdc, old);
}

unsafe fn paint_toolbar(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc_screen = BeginPaint(hwnd, &mut ps);
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let (w, h) = (client.right.max(1), client.bottom.max(1));

    // 깜빡임 없이 그리기 위해 메모리 DC에 그린 뒤 한 번에 복사
    let hdc = CreateCompatibleDC(hdc_screen);
    let bmp = CreateCompatibleBitmap(hdc_screen, w, h);
    let old_bmp = SelectObject(hdc, HGDIOBJ(bmp.0));

    let t = theme();
    let st = &G_TOOLBAR;
    let flags = &st.flags;
    let layout = toolbar_layout(w);

    FillRect(hdc, &client, t.toolbar_brush);
    // 상단바 아래 구분선 (상단바↔에디터)
    let bottom_line = RECT { left: 0, top: h - 1, right: w, bottom: h };
    FillRect(hdc, &bottom_line, t.separator_brush);

    let is_hover = |p: Part| st.hover == Some(p) && (st.pressed.is_none() || st.pressed == Some(p));
    let is_pressed = |p: Part| st.pressed == Some(p) && st.hover == Some(p);

    // 도형 (GDI+)
    let mut g: *mut GpGraphics = std::ptr::null_mut();
    if GdipCreateFromHDC(hdc, &mut g) == Status(0) {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);

        // 한/A 세그먼트: 바탕 + 선택 칸
        if !layout.drawing {
            fill_round_rect(g, layout.segment, px(SEG_RADIUS as i32) as f32, t.segment_bg);
        }
        for (part, selected) in [(Part::Han, flags.han), (Part::Eng, !flags.han)] {
            let Some(cell) = layout.rect(part) else { continue };
            let cell = inset(cell, px(SEG_INSET));
            let radius = (px(SEG_RADIUS as i32) - px(SEG_INSET)) as f32;
            if selected {
                fill_round_rect(g, cell, radius, t.accent);
            } else if is_pressed(part) {
                fill_round_rect(g, cell, radius, t.pressed);
            } else if is_hover(part) {
                fill_round_rect(g, cell, radius, t.hover);
            }
        }

        // 버튼 바탕 (켜짐·눌림·hover)
        let buttons = [
            (Part::Tabs, flags.tabs),
            (Part::Newlines, flags.newlines),
            (Part::Wrap, flags.wrap),
            (Part::Lens, flags.lens),
            (Part::Draw, flags.drawing),
            (Part::Opacity, flags.transparency > 0),
            (Part::Pin, flags.topmost),
            (Part::Pen, flags.tool == Tool::Pen),
            (Part::Eraser, flags.tool == Tool::Eraser),
            (Part::Hand, flags.tool == Tool::Hand),
            (Part::PenStyle, false),
            (Part::Copy, false),
            (Part::Save, false),
        ];
        for (part, on) in buttons {
            let Some(r) = layout.rect(part) else { continue };
            let radius = px(BTN_RADIUS as i32) as f32;
            let fill = match (on, is_pressed(part), is_hover(part)) {
                (true, true, _) => Some(t.accent_soft),
                (true, false, true) => Some(t.accent_soft_hover),
                (true, false, false) => Some(t.accent_soft),
                (false, true, _) => Some(t.pressed),
                (false, false, true) => Some(t.hover),
                (false, false, false) => None,
            };
            if let Some(color) = fill {
                fill_round_rect(g, r, radius, color);
            }
        }

        if is_pressed(Part::Close) || is_hover(Part::Close) {
            let color = if is_pressed(Part::Close) { CLOSE_PRESSED_BG } else { CLOSE_HOVER_BG };
            fill_round_rect(g, layout.close, px(BTN_RADIUS as i32) as f32, color);
        }

        // 색/굵기 버튼: 지금 펜으로 찍은 점 모양
        if let Some(r) = layout.rect(Part::PenStyle) {
            let size = px((flags.pen_width as i32).min(CTRL_H - 8));
            let dot = centered_square(r, size);
            fill_round_rect(g, dot, size as f32 / 2.0, flags.pen_color);
            stroke_round_rect(g, centered_square(r, size + px(4)), size as f32 / 2.0 + px(2) as f32, t.badge_border);
        }

        // 단축키 배지 테두리
        let badge_radius = px(BADGE_RADIUS as i32) as f32;
        if let Some(r) = layout.rect(Part::ModeBadge) {
            if is_hover(Part::ModeBadge) {
                fill_round_rect(g, r, badge_radius, t.hover);
            }
            stroke_round_rect(g, r, badge_radius, t.badge_border);
        }
        if let Some(r) = layout.wrap_badge.filter(|_| !layout.drawing) {
            stroke_round_rect(g, r, badge_radius, t.badge_border);
        }

        GdipDeleteGraphics(g);
    }

    if G_APP_ICON != HICON(0 as _) {
        let r = layout.app_icon;
        let _ = DrawIconEx(hdc, r.left, r.top, G_APP_ICON, r.right - r.left, r.bottom - r.top, 0, None, DI_NORMAL);
    }

    // 글자 (GDI, ClearType)
    let _ = SetBkMode(hdc, TRANSPARENT);
    if let Some(fonts) = G_TB_FONTS.as_ref() {
        let on_off = |on: bool| if on { t.accent } else { t.text };
        let icon = |glyph: &str, r: RECT, on: bool| draw_text_centered(hdc, fonts.icon, glyph, r, on_off(on));

        if layout.drawing {
            let [pen, eraser, hand, _, copy, save] = layout.tools;
            icon(GLYPH_PEN, pen, flags.tool == Tool::Pen);
            icon(GLYPH_ERASER, eraser, flags.tool == Tool::Eraser);
            icon(GLYPH_HAND, hand, flags.tool == Tool::Hand);
            icon(GLYPH_COPY, copy, false);
            icon(GLYPH_SAVE, save, false);
        } else {
            let han_color = if flags.han { t.on_accent } else { t.text };
            let eng_color = if flags.han { t.text } else { t.on_accent };
            draw_text_centered(hdc, fonts.mode, "한", layout.han, han_color);
            draw_text_centered(hdc, fonts.mode, "A", layout.eng, eng_color);

            draw_text_centered(hdc, fonts.symbol, MARK_TAB, layout.tabs, on_off(flags.tabs));
            draw_text_centered(hdc, fonts.symbol, MARK_NEWLINE, layout.newlines, on_off(flags.newlines));
            icon(GLYPH_WRAP, RECT { right: layout.wrap.left + px(BTN_W), ..layout.wrap }, flags.wrap);
            icon(GLYPH_LENS, layout.lens, flags.lens);
        }
        icon(GLYPH_DRAW, layout.draw, flags.drawing);
        icon(GLYPH_OPACITY, layout.opacity, flags.transparency > 0);
        icon(if flags.topmost { GLYPH_PINNED } else { GLYPH_PIN }, layout.pin, flags.topmost);
        let close_color = if is_hover(Part::Close) { CLOSE_HOVER_TEXT } else { t.text };
        draw_text_centered(hdc, fonts.close, GLYPH_CLOSE, layout.close, close_color);

        if let Some(r) = layout.rect(Part::ModeBadge) {
            draw_text_centered(hdc, fonts.badge, app_info::SHORTCUT_TOGGLE_MODE, r, t.text_secondary);
        }
        if let Some(r) = layout.wrap_badge.filter(|_| !layout.drawing) {
            draw_text_centered(hdc, fonts.badge, app_info::SHORTCUT_WORD_WRAP, r, t.text_secondary);
        }
    }

    let _ = BitBlt(hdc_screen, 0, 0, w, h, hdc, 0, 0, SRCCOPY);
    SelectObject(hdc, old_bmp);
    let _ = DeleteObject(HGDIOBJ(bmp.0));
    let _ = DeleteDC(hdc);
    let _ = EndPaint(hwnd, &ps);
}

// --- 상단바 툴팁 (영역별) ---

unsafe fn part_tooltip(part: Part) -> String {
    match part {
        Part::Han | Part::Eng | Part::ModeBadge => {
            format!("Hangul / English  ({})", app_info::SHORTCUT_TOGGLE_MODE)
        }
        Part::Tabs => format!("Show tabs  ({MARK_TAB})"),
        Part::Newlines => format!("Show line breaks  ({MARK_NEWLINE})"),
        Part::Wrap => format!("Word wrap  ({})", app_info::SHORTCUT_WORD_WRAP),
        Part::Lens => format!("Translate lens: hover over a Japanese or English line  ({})", app_info::SHORTCUT_LENS),
        Part::Draw if G_TOOLBAR.flags.drawing => "Back to text editor".to_string(),
        Part::Draw => "Drawing canvas".to_string(),
        Part::Opacity => format!("Transparency  ({}%)", G_TOOLBAR.flags.transparency),
        Part::Pin => "Always on top".to_string(),
        Part::Close => "Close to tray".to_string(),
        Part::Pen => "Pen  (P)".to_string(),
        Part::Eraser => "Eraser  (E)  ·  Clear all  (Del)".to_string(),
        Part::Hand => "Hand: drag to move  (H)".to_string(),
        Part::PenStyle => "Pen color and width".to_string(),
        Part::Copy => "Copy image  (Ctrl+C)".to_string(),
        Part::Save => "Save as PNG  (Ctrl+S)".to_string(),
    }
}

/// 상태에 따라 바뀌는 툴팁 문구를 다시 넣는다.
unsafe fn update_tooltip_text(part: Part) {
    if G_TOOLTIP_HWND == HWND(0 as _) {
        return;
    }
    let text: Vec<u16> = part_tooltip(part).encode_utf16().chain(std::iter::once(0)).collect();
    let ti = TTTOOLINFOW {
        cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
        hwnd: G_TOOLBAR_HWND,
        uId: part as usize,
        lpszText: PWSTR(text.as_ptr() as *mut u16),
        ..Default::default()
    };
    SendMessageW(G_TOOLTIP_HWND, TTM_UPDATETIPTEXTW, WPARAM(0), LPARAM(&ti as *const _ as isize));
}

/// 투명도 버튼의 화면 좌표 (슬라이더 팝업 위치 기준).
pub unsafe fn opacity_button_screen_rect() -> RECT {
    part_screen_rect(Part::Opacity)
}

/// 색/굵기 버튼의 화면 좌표 (펜 팝업 위치 기준).
pub unsafe fn pen_style_button_screen_rect() -> RECT {
    part_screen_rect(Part::PenStyle)
}

unsafe fn part_screen_rect(part: Part) -> RECT {
    if G_TOOLBAR_HWND == HWND(0 as _) {
        return RECT::default();
    }
    let r = toolbar_layout(client_width(G_TOOLBAR_HWND)).rect(part).unwrap_or_default();
    let mut pts = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
    MapWindowPoints(G_TOOLBAR_HWND, None, &mut pts);
    RECT { left: pts[0].x, top: pts[0].y, right: pts[1].x, bottom: pts[1].y }
}

unsafe fn create_toolbar_tooltips(owner: HWND, toolbar: HWND, hinstance: HINSTANCE) {
    let icc = INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_BAR_CLASSES,
    };
    let _ = InitCommonControlsEx(&icc);

    let tip = CreateWindowExW(
        WS_EX_TOPMOST,
        w!("tooltips_class32"),
        None,
        WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        owner,
        None,
        hinstance,
        None,
    )
    .unwrap_or(HWND(0 as _));
    if tip == HWND(0 as _) {
        return;
    }
    G_TOOLTIP_HWND = tip;
    apply_control_theme(tip);

    let layout = toolbar_layout(client_width(toolbar));
    for part in ALL_PARTS {
        // TTM_ADDTOOLW는 문자열을 내부 복사하므로 임시 버퍼로 충분하다
        let text: Vec<u16> = part_tooltip(part).encode_utf16().chain(std::iter::once(0)).collect();
        let ti = TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_SUBCLASS,
            hwnd: toolbar,
            uId: part as usize,
            rect: layout.rect(part).unwrap_or_default(),
            lpszText: PWSTR(text.as_ptr() as *mut u16),
            ..Default::default()
        };
        SendMessageW(tip, TTM_ADDTOOLW, WPARAM(0), LPARAM(&ti as *const _ as isize));
    }
}

unsafe fn update_tooltip_rects(toolbar: HWND) {
    if G_TOOLTIP_HWND == HWND(0 as _) {
        return;
    }
    let layout = toolbar_layout(client_width(toolbar));
    for part in ALL_PARTS {
        let ti = TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            hwnd: toolbar,
            uId: part as usize,
            rect: layout.rect(part).unwrap_or_default(),
            ..Default::default()
        };
        SendMessageW(G_TOOLTIP_HWND, TTM_NEWTOOLRECTW, WPARAM(0), LPARAM(&ti as *const _ as isize));
    }
}

/// 테마 변경 후 상단바·툴팁을 다시 그린다.
pub unsafe fn refresh_toolbar_theme() {
    apply_control_theme(G_TOOLTIP_HWND);
    if G_TOOLBAR_HWND != HWND(0 as _) {
        let _ = InvalidateRect(G_TOOLBAR_HWND, None, false);
    }
}

// ---------- 행 번호 거터 ----------

const GUTTER_CLASS: PCWSTR = w!("k2g_gutter");

unsafe fn register_gutter_class(hinstance: HINSTANCE) {
    static mut REGISTERED: bool = false;
    if REGISTERED {
        return;
    }
    let wc = WNDCLASSW {
        lpfnWndProc: Some(gutter_wnd_proc),
        hInstance: hinstance,
        lpszClassName: GUTTER_CLASS,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    };
    RegisterClassW(&wc);
    REGISTERED = true;
}

unsafe fn create_line_gutter(parent: HWND, hinstance: HINSTANCE) -> HWND {
    register_gutter_class(hinstance);
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        GUTTER_CLASS,
        None,
        WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
        0,
        toolbar_height(),
        gutter_width(),
        1,
        parent,
        None,
        hinstance,
        None,
    )
    .unwrap_or(HWND(0 as _));
    G_GUTTER_HWND = hwnd;
    hwnd
}

/// 거터가 행 번호 계산에 사용할 에디터 핸들을 지정한다 (Wrap 토글로 재생성 시 갱신).
pub unsafe fn set_gutter_target(hwnd_edit: HWND) {
    G_GUTTER_EDIT = hwnd_edit;
    invalidate_gutter();
}

/// 거터를 다시 그리게 한다 (스크롤·입력·리사이즈 후 호출).
pub unsafe fn invalidate_gutter() {
    if G_GUTTER_HWND != HWND(0 as _) {
        let _ = InvalidateRect(G_GUTTER_HWND, None, false);
    }
}

unsafe extern "system" fn gutter_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_gutter(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let edit = G_GUTTER_EDIT;
            if edit != HWND(0 as _) {
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let (top, line_height) = edit_line_metrics(hwnd, edit);
                let first_visible =
                    SendMessageW(edit, EM_GETFIRSTVISIBLELINE, WPARAM(0), LPARAM(0)).0 as i32;
                G_GUTTER_CLICK_LINE = if y < top {
                    -1
                } else {
                    first_visible + (y - top) / line_height
                };
                let parent = GetParent(hwnd).unwrap_or_default();
                SendMessageW(
                    parent,
                    WM_COMMAND,
                    WPARAM((BN_CLICKED as usize) << 16 | IDC_GUTTER_LINE as usize),
                    LPARAM(hwnd.0 as isize),
                );
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 에디터 포맷 영역 상단 y와 행 높이 (거터 그리기·클릭 판정 공용).
unsafe fn edit_line_metrics(gutter: HWND, edit: HWND) -> (i32, i32) {
    let hdc = GetDC(gutter);
    let hfont = HFONT(SendMessageW(edit, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _);
    let old_font = if hfont != HFONT(0 as _) {
        SelectObject(hdc, HGDIOBJ(hfont.0))
    } else {
        HGDIOBJ(0 as _)
    };
    let mut tm = TEXTMETRICW::default();
    let _ = GetTextMetricsW(hdc, &mut tm);
    if old_font != HGDIOBJ(0 as _) {
        SelectObject(hdc, old_font);
    }
    ReleaseDC(gutter, hdc);

    let mut fmt_rect = RECT::default();
    SendMessageW(
        edit,
        EM_GETRECT,
        WPARAM(0),
        LPARAM(&mut fmt_rect as *mut _ as isize),
    );
    (fmt_rect.top, (tm.tmHeight + tm.tmExternalLeading).max(1))
}

/// 거터에서 클릭한 행이 속한 논리 행 전체 선택 범위 (개행은 제외해 캐럿이 그 행에 남는다).
/// 텍스트가 없는 아래쪽 빈 영역을 클릭했으면 None.
pub unsafe fn gutter_click_selection() -> Option<(u32, u32)> {
    let edit = G_GUTTER_EDIT;
    let line = G_GUTTER_CLICK_LINE;
    if edit == HWND(0 as _) || line < 0 {
        return None;
    }
    let line_count = SendMessageW(edit, EM_GETLINECOUNT, WPARAM(0), LPARAM(0)).0 as i32;
    if line >= line_count {
        return None;
    }
    let char_index = SendMessageW(edit, EM_LINEINDEX, WPARAM(line as usize), LPARAM(0)).0;
    if char_index < 0 {
        return None;
    }
    let buf = EditBuffer(edit).text_utf16();
    let pos = (char_index as usize).min(buf.len());
    let newline = '\n' as u16;
    let start = buf[..pos].iter().rposition(|&c| c == newline).map_or(0, |i| i + 1);
    let end = buf[pos..]
        .iter()
        .position(|&c| c == newline || c == '\r' as u16)
        .map_or(buf.len(), |i| pos + i);
    Some((start as u32, end as u32))
}

/// 행 번호를 숫자당 같은 폭(0~9 중 가장 넓은 글자)의 칸에 오른쪽 정렬로 그린다.
unsafe fn draw_line_number(hdc: HDC, number: usize, right: i32, top: i32, bottom: i32, cell_w: i32) {
    let digits: Vec<u16> = number.to_string().encode_utf16().collect();
    let mut x = right;
    for &d in digits.iter().rev() {
        let mut ch = [d];
        let mut rect = RECT { left: x - cell_w, top, right: x, bottom };
        DrawTextW(hdc, &mut ch, &mut rect, DT_CENTER | DT_TOP | DT_SINGLELINE | DT_NOCLIP);
        x -= cell_w;
    }
}

unsafe fn max_digit_width(hdc: HDC) -> i32 {
    ('0'..='9')
        .map(|c| {
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(hdc, &[c as u16], &mut size);
            size.cx
        })
        .max()
        .unwrap_or(0)
}

unsafe fn paint_gutter(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);

    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client).ok();
    FillRect(hdc, &client, theme().gutter_brush);

    // 거터↔에디터 구분선 (오른쪽 끝 1px)
    let separator_rect = RECT {
        left: client.right - 1,
        top: client.top,
        right: client.right,
        bottom: client.bottom,
    };
    FillRect(hdc, &separator_rect, theme().separator_brush);

    let edit = G_GUTTER_EDIT;
    if edit == HWND(0 as _) {
        let _ = EndPaint(hwnd, &ps);
        return;
    }

    // 에디터와 같은 폰트로 행 높이를 일치시키고, 포맷 영역 상단 오프셋에 맞춰 시작 y를 정렬
    let (fmt_top, line_height) = edit_line_metrics(hwnd, edit);
    let hfont = HFONT(SendMessageW(edit, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _);
    let old_font = if hfont != HFONT(0 as _) {
        SelectObject(hdc, HGDIOBJ(hfont.0))
    } else {
        HGDIOBJ(0 as _)
    };

    // 현재 행용 굵은 폰트 (에디터 폰트에서 굵기만 바꾼다)
    let mut bold_font = HFONT(0 as _);
    if hfont != HFONT(0 as _) {
        let mut lf = LOGFONTW::default();
        let got = GetObjectW(
            HGDIOBJ(hfont.0),
            std::mem::size_of::<LOGFONTW>() as i32,
            Some(&mut lf as *mut _ as *mut _),
        );
        if got != 0 {
            lf.lfWeight = FW_BOLD.0 as i32;
            bold_font = CreateFontIndirectW(&lf);
        }
    }

    // 숫자 칸 폭: 일반·굵은 폰트 모두에서 가장 넓은 숫자 기준
    let mut cell_w = max_digit_width(hdc);
    if bold_font != HFONT(0 as _) {
        SelectObject(hdc, HGDIOBJ(bold_font.0));
        cell_w = cell_w.max(max_digit_width(hdc));
        if hfont != HFONT(0 as _) {
            SelectObject(hdc, HGDIOBJ(hfont.0));
        }
    }

    let first_visible =
        SendMessageW(edit, EM_GETFIRSTVISIBLELINE, WPARAM(0), LPARAM(0)).0 as i32;
    let line_count = SendMessageW(edit, EM_GETLINECOUNT, WPARAM(0), LPARAM(0)).0 as i32;

    let text_len = GetWindowTextLengthW(edit) as usize;
    let mut buf: Vec<u16> = vec![0u16; text_len + 1];
    GetWindowTextW(edit, &mut buf);
    buf.truncate(text_len);

    // 현재 커서(캐럿)가 속한 논리 행 번호 계산
    let newline = '\n' as u16;
    let mut sel_start = 0u32;
    let mut sel_end = 0u32;
    SendMessageW(
        edit,
        EM_GETSEL_RAW,
        WPARAM(&mut sel_start as *mut _ as usize),
        LPARAM(&mut sel_end as *mut _ as isize),
    );
    let caret = (sel_end as usize).min(buf.len());
    let caret_line = buf[..caret].iter().filter(|&&c| c == newline).count() + 1;

    let _ = SetBkMode(hdc, TRANSPARENT);

    let visible_rows = client.bottom / line_height + 1;
    // 시각행 시작 문자 인덱스는 단조 증가하므로 개행 수를 증분 계산한다
    let mut scan_pos: usize = 0;
    let mut newlines_before: usize = 0;

    for i in 0..visible_rows {
        let vl = first_visible + i;
        if vl >= line_count {
            break;
        }
        let char_start = SendMessageW(edit, EM_LINEINDEX, WPARAM(vl as usize), LPARAM(0)).0;
        if char_start < 0 {
            break;
        }
        let char_start = (char_start as usize).min(buf.len());

        while scan_pos < char_start {
            if buf[scan_pos] == newline {
                newlines_before += 1;
            }
            scan_pos += 1;
        }

        // 논리 행의 첫 시각행에만 번호를 표시 (Wrap으로 꺾인 행은 공백)
        let is_logical_start = char_start == 0 || buf.get(char_start - 1) == Some(&newline);
        if !is_logical_start {
            continue;
        }

        let line_no = newlines_before + 1;
        // 현재 커서 행은 강조색(상단바 accent) 굵은 글씨로 표시
        let current = line_no == caret_line;
        let _ = SetTextColor(
            hdc,
            if current { theme().line_number_current } else { theme().line_number },
        );
        if current && bold_font != HFONT(0 as _) {
            SelectObject(hdc, HGDIOBJ(bold_font.0));
        }

        draw_line_number(
            hdc,
            line_no,
            client.right - px(8),
            fmt_top + i * line_height,
            fmt_top + (i + 1) * line_height,
            cell_w,
        );

        if current && bold_font != HFONT(0 as _) && hfont != HFONT(0 as _) {
            SelectObject(hdc, HGDIOBJ(hfont.0));
        }
    }

    if old_font != HGDIOBJ(0 as _) {
        SelectObject(hdc, old_font);
    }
    if bold_font != HFONT(0 as _) {
        let _ = DeleteObject(HGDIOBJ(bold_font.0));
    }
    let _ = EndPaint(hwnd, &ps);
}

// ---------- 에디터 ----------

/// wrap 설정에 맞는 멀티라인 EDIT 컨트롤을 생성한다.
/// word_wrap=true 이면 가로 스크롤 없이 자동 줄바꿈, false 이면 가로 스크롤 활성.
pub unsafe fn create_edit_control(
    parent: HWND,
    hinstance: HINSTANCE,
    word_wrap: bool,
    width: i32,
    height: i32,
) -> HWND {
    let mut style = WS_CHILD
        | WS_VISIBLE
        | WS_CLIPSIBLINGS
        | WS_VSCROLL
        | WINDOW_STYLE(ES_MULTILINE as u32)
        | WINDOW_STYLE(ES_AUTOVSCROLL as u32)
        | WINDOW_STYLE(ES_WANTRETURN as u32);

    if !word_wrap {
        style |= WS_HSCROLL | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
    }

    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("EDIT"),
        None,
        style,
        gutter_width(),
        toolbar_height(),
        width.max(1),
        height.max(1),
        parent,
        None,
        hinstance,
        None,
    )
    .unwrap_or(HWND(0 as _));
    // 기본 입력 한도(32,767자)를 해제한다 (0 = 최대)
    SendMessageW(hwnd, EM_SETLIMITTEXT_RAW, WPARAM(0), LPARAM(0));
    // 스크롤바를 라이트/다크 테마에 맞춘다
    apply_control_theme(hwnd);
    apply_editor_padding(hwnd);
    hwnd
}

/// 에디터 포맷 영역에 상단·왼쪽 여백을 준다.
/// WM_SIZE·WM_SETFONT·테마 변경이 포맷 영역을 재계산하므로 그 이후마다 다시 호출해야 한다.
pub unsafe fn apply_editor_padding(hwnd_edit: HWND) {
    if hwnd_edit == HWND(0 as _) {
        return;
    }
    let mut rect = RECT::default();
    GetClientRect(hwnd_edit, &mut rect).ok();
    rect.top += px(EDITOR_PADDING_TOP);
    rect.left += px(EDITOR_PADDING_LEFT);
    SendMessageW(
        hwnd_edit,
        EM_SETRECT,
        WPARAM(0),
        LPARAM(&rect as *const _ as isize),
    );
}

/// 탭 너비를 현재 폰트의 공백 4개 너비에 맞춘다.
/// EM_SETTABSTOPS는 대화상자 단위(평균 글자 폭의 1/4)를 받으므로 px을 환산한다.
/// WM_SETFONT로 폰트가 바뀔 때마다(시작·Wrap 토글·DPI 변경) 다시 호출해야 한다.
pub unsafe fn apply_tab_width(hwnd_edit: HWND) {
    if hwnd_edit == HWND(0 as _) {
        return;
    }
    let hfont = HFONT(SendMessageW(hwnd_edit, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as _);
    let hdc = GetDC(hwnd_edit);
    let old_font = if hfont != HFONT(0 as _) {
        SelectObject(hdc, HGDIOBJ(hfont.0))
    } else {
        HGDIOBJ(0 as _)
    };

    let mut space = SIZE::default();
    let _ = GetTextExtentPoint32W(hdc, &[' ' as u16], &mut space);
    // EDIT가 대화상자 단위 환산에 쓰는 평균 글자 폭 (GdiGetCharDimensions와 같은 방식)
    let alphabet: Vec<u16> = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
        .encode_utf16()
        .collect();
    let mut extent = SIZE::default();
    let _ = GetTextExtentPoint32W(hdc, &alphabet, &mut extent);
    let ave_char_w = (extent.cx / 26 + 1) / 2;

    if old_font != HGDIOBJ(0 as _) {
        SelectObject(hdc, old_font);
    }
    ReleaseDC(hwnd_edit, hdc);

    if space.cx <= 0 || ave_char_w <= 0 {
        return;
    }
    let target_px = space.cx * TAB_WIDTH_SPACES;
    let tab_dlu: i32 = (target_px * 4 + ave_char_w / 2) / ave_char_w;
    SendMessageW(
        hwnd_edit,
        EM_SETTABSTOPS_RAW,
        WPARAM(1),
        LPARAM(&tab_dlu as *const i32 as isize),
    );
    let _ = InvalidateRect(hwnd_edit, None, true);
}

// ---------- 탭(→)·개행(↵) 표시 ----------
//
// EDIT에는 공백 문자 표시 기능이 없다. 표시가 켜져 있으면 edit_proc가 WM_PAINT를 가로채
// 메모리 DC에 EDIT 본문(WM_PRINTCLIENT)과 기호를 함께 그린 뒤 한 번에 화면으로 복사한다.
// 화면에 덧그리지 않으므로 깜빡이거나 지난 기호가 남지 않는다.
// EDIT가 WM_PAINT 밖에서 직접 그린 경우(입력·선택·스크롤)는 edit_proc가 다시 그리기를 요청한다.

const MARK_FONT_FACE: PCWSTR = w!("Segoe UI Symbol");
const EM_POSFROMCHAR_RAW: u32 = 0x00D6;
const WM_PRINTCLIENT_RAW: u32 = 0x0318;
const PRF_CLIENT_RAW: isize = 0x0004;

static mut G_SHOW_TABS: bool = false;
static mut G_SHOW_NEWLINES: bool = false;

/// 탭·개행 표시를 켜고 끈다.
pub unsafe fn set_whitespace_marks(hwnd_edit: HWND, tabs: bool, newlines: bool) {
    G_SHOW_TABS = tabs;
    G_SHOW_NEWLINES = newlines;
    if hwnd_edit != HWND(0 as _) {
        let _ = InvalidateRect(hwnd_edit, None, true);
    }
}

pub unsafe fn whitespace_marks_enabled() -> bool {
    G_SHOW_TABS || G_SHOW_NEWLINES
}

unsafe fn pos_from_char(edit: HWND, index: usize) -> Option<(i32, i32)> {
    let pos = SendMessageW(edit, EM_POSFROMCHAR_RAW, WPARAM(index), LPARAM(0)).0;
    if pos == -1 {
        return None;
    }
    Some(((pos & 0xFFFF) as i16 as i32, ((pos >> 16) & 0xFFFF) as i16 as i32))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// 탭 칸 [x0, x1), 행 위쪽 y
    Tab { x0: i32, x1: i32, y: i32 },
    /// 행 끝 x, 행 위쪽 y
    Newline { x: i32, y: i32 },
}

/// 보이는 행에서 탭 칸과 논리 행 끝(Wrap으로 꺾인 자리는 제외)을 찾는다.
unsafe fn collect_marks(edit: HWND, fmt: &RECT) -> Vec<Mark> {
    let text_len = GetWindowTextLengthW(edit) as usize;
    let mut text: Vec<u16> = vec![0u16; text_len + 1];
    GetWindowTextW(edit, &mut text);
    text.truncate(text_len);

    let (cr, lf, tab) = ('\r' as u16, '\n' as u16, '\t' as u16);
    let mut marks = Vec::new();
    let first = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, WPARAM(0), LPARAM(0)).0.max(0) as usize;
    let count = SendMessageW(edit, EM_GETLINECOUNT, WPARAM(0), LPARAM(0)).0.max(0) as usize;
    for line in first..count {
        let start = SendMessageW(edit, EM_LINEINDEX, WPARAM(line), LPARAM(0)).0;
        if start < 0 || start as usize >= text.len() {
            break;
        }
        let start = start as usize;
        let Some((_, top)) = pos_from_char(edit, start) else { break };
        if top >= fmt.bottom {
            break;
        }
        let next = if line + 1 < count {
            (SendMessageW(edit, EM_LINEINDEX, WPARAM(line + 1), LPARAM(0)).0.max(0) as usize)
                .min(text.len())
        } else {
            text.len()
        };
        // 다음 시각행이 \r\n 바로 뒤에서 시작하면 논리 행 끝
        let logical_end = next >= start + 2 && text[next - 2] == cr && text[next - 1] == lf;
        let content_end = if logical_end { next - 2 } else { next };

        if G_SHOW_TABS {
            for i in start..content_end {
                if text[i] != tab {
                    continue;
                }
                let Some((x0, y)) = pos_from_char(edit, i) else { continue };
                // 탭 칸 끝 = 다음 글자 위치 (같은 행일 때)
                let x1 = match pos_from_char(edit, i + 1) {
                    Some((x, ny)) if ny == y && x > x0 => x,
                    _ => x0 + px(12),
                };
                marks.push(Mark::Tab { x0, x1, y });
            }
        }
        if G_SHOW_NEWLINES && logical_end {
            if let Some((x, y)) = pos_from_char(edit, next - 2) {
                marks.push(Mark::Newline { x, y });
            }
        }
    }
    marks
}

unsafe fn draw_line(hdc: HDC, points: &[(i32, i32)]) {
    let Some(&(x, y)) = points.first() else { return };
    let _ = MoveToEx(hdc, x, y, None);
    for &(x, y) in &points[1..] {
        let _ = LineTo(hdc, x, y);
    }
}

/// 기호를 선으로 그린다. 탭 화살표는 탭 칸 안에, ↵는 행 끝 뒤 한 칸 안에 맞춘다.
unsafe fn draw_marks(hdc: HDC, marks: &[Mark], line_height: i32) {
    let pen = CreatePen(PS_SOLID, px(1).max(1), theme().line_number);
    let old_pen = SelectObject(hdc, HGDIOBJ(pen.0));
    let mid = |y: i32| y + line_height / 2;
    for &mark in marks {
        match mark {
            Mark::Tab { x0, x1, y } => {
                let w = x1 - x0;
                let pad = (w / 6).max(1);
                let (mut a, mut b) = (x0 + pad, x1 - pad);
                let ym = mid(y);
                if b - a < 3 {
                    // 글자가 탭 위치 바로 앞까지 와서 탭 칸이 아주 좁으면 칸을 꽉 채워 작은 화살촉만 그린다
                    a = x0;
                    b = x1 - 1;
                    if b - a < 1 {
                        continue;
                    }
                    let head = (b - a).clamp(1, 2);
                    draw_line(hdc, &[(b - head, ym - head), (b, ym), (b - head - 1, ym + head + 1)]);
                    continue;
                }
                let head = ((b - a) / 3).clamp(2, (line_height / 5).max(2));
                draw_line(hdc, &[(a, ym), (b, ym)]);
                draw_line(hdc, &[(b - head, ym - head), (b, ym), (b - head - 1, ym + head + 1)]);
            }
            Mark::Newline { x, y } => {
                let size = (line_height * 9 / 20).max(6);
                let left = x + px(2);
                let right = left + size;
                let ym = mid(y);
                let top = ym - size / 2;
                let base = ym + size / 4;
                let head = (size / 3).max(2);
                draw_line(hdc, &[(right, top), (right, base), (left, base)]);
                draw_line(hdc, &[(left + head, base - head), (left, base), (left + head + 1, base + head + 1)]);
            }
        }
    }
    SelectObject(hdc, old_pen);
    let _ = DeleteObject(HGDIOBJ(pen.0));
}

/// 표시가 켜져 있을 때 EDIT의 WM_PAINT 처리: 본문과 기호를 메모리 DC에 그린 뒤 한 번에 복사한다.
/// `orig`는 서브클래싱 전 EDIT 창 프로시저.
pub unsafe fn paint_edit_with_marks(edit: HWND, orig: WNDPROC) {
    let mut ps = PAINTSTRUCT::default();
    let hdc_screen = BeginPaint(edit, &mut ps);
    let mut client = RECT::default();
    let _ = GetClientRect(edit, &mut client);
    let (w, h) = (client.right.max(1), client.bottom.max(1));

    let hdc = CreateCompatibleDC(hdc_screen);
    let bmp = CreateCompatibleBitmap(hdc_screen, w, h);
    let old_bmp = SelectObject(hdc, HGDIOBJ(bmp.0));

    FillRect(hdc, &client, editor_bg_brush());
    CallWindowProcW(orig, edit, WM_PRINTCLIENT_RAW, WPARAM(hdc.0 as usize), LPARAM(PRF_CLIENT_RAW));

    let mut fmt = RECT::default();
    SendMessageW(edit, EM_GETRECT, WPARAM(0), LPARAM(&mut fmt as *mut _ as isize));
    let (_, line_height) = edit_line_metrics(edit, edit);
    let marks = collect_marks(edit, &fmt);
    let _ = SaveDC(hdc);
    IntersectClipRect(hdc, fmt.left, fmt.top, fmt.right, fmt.bottom);
    draw_marks(hdc, &marks, line_height);
    let _ = RestoreDC(hdc, -1);

    let _ = BitBlt(hdc_screen, 0, 0, w, h, hdc, 0, 0, SRCCOPY);
    SelectObject(hdc, old_bmp);
    let _ = DeleteObject(HGDIOBJ(bmp.0));
    let _ = DeleteDC(hdc);
    let _ = EndPaint(edit, &ps);
}

/// 상단바·거터·에디터 컨트롤을 생성한다.
pub unsafe fn create_editor_controls(parent: HWND, word_wrap: bool) -> EditorControls {
    let mut rect = RECT::default();
    GetClientRect(parent, &mut rect).ok();
    let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap().into();

    let hwnd_toolbar = create_toolbar(parent, hinstance);
    let hwnd_gutter = create_line_gutter(parent, hinstance);
    let hedit = create_edit_control(
        parent,
        hinstance,
        word_wrap,
        rect.right - gutter_width(),
        rect.bottom - toolbar_height(),
    );
    set_gutter_target(hedit);

    EditorControls {
        hwnd_toolbar,
        hwnd_gutter,
        hwnd_edit: hedit,
    }
}

/// 상단바·거터·에디터·그림판 크기를 새 클라이언트 영역에 맞게 조정한다 (숨은 창도 함께).
///
/// 최소 폭은 WM_GETMINMAXINFO로 막는다. DeferWindowPos로 원자 배치한다.
pub unsafe fn resize_editor_controls(
    hwnd_toolbar: HWND,
    hwnd_gutter: HWND,
    hwnd_edit: HWND,
    hwnd_canvas: HWND,
    width: i32,
    height: i32,
) {
    let width = width.max(1);
    let height = height.max(1);
    let bar_h = toolbar_height();
    let gutter_w = gutter_width();
    let edit_h = (height - bar_h).max(1);
    let edit_w = (width - gutter_w).max(1);

    let Ok(mut hdwp) = BeginDeferWindowPos(4) else {
        return;
    };

    // 실패 시 HDWP는 무효이므로 즉시 중단한다
    macro_rules! defer {
        ($hwnd:expr, $x:expr, $y:expr, $cx:expr, $cy:expr) => {
            if $hwnd != HWND(0 as _) {
                match DeferWindowPos(
                    hdwp,
                    $hwnd,
                    HWND(0 as _),
                    $x,
                    $y,
                    $cx,
                    $cy,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                ) {
                    Ok(next) => hdwp = next,
                    Err(_) => return,
                }
            }
        };
    }

    defer!(hwnd_toolbar, 0, 0, width, bar_h);
    defer!(hwnd_gutter, 0, bar_h, gutter_w, edit_h);
    defer!(hwnd_edit, gutter_w, bar_h, edit_w, edit_h);
    defer!(hwnd_canvas, 0, bar_h, width, edit_h);

    let _ = EndDeferWindowPos(hdwp);

    if hwnd_gutter != HWND(0 as _) {
        let _ = InvalidateRect(hwnd_gutter, None, true);
    }
    if hwnd_edit != HWND(0 as _) {
        apply_editor_padding(hwnd_edit);
    }
}

/// 항상 위 설정을 창에 즉시 반영한다.
pub unsafe fn apply_always_on_top(hwnd: HWND, on_top: bool) {
    let insert_after = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
    SetWindowPos(hwnd, insert_after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE).ok();
}

/// 종료 시 GDI 자원 해제.
pub unsafe fn cleanup() {
    cleanup_theme();
    delete_toolbar_fonts();
    if G_GDIPLUS_TOKEN != 0 {
        GdiplusShutdown(G_GDIPLUS_TOKEN);
        G_GDIPLUS_TOKEN = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_toolbar_fits_at_min_width_with_drag_space() {
        unsafe {
            let width = min_client_width();
            for drawing in [false, true] {
                let layout = ToolbarLayout { drawing, ..toolbar_layout(width) };
                let mut rects: Vec<RECT> = ALL_PARTS.into_iter().filter_map(|p| layout.rect(p)).collect();
                rects.push(layout.app_icon);
                rects.sort_by_key(|r| r.left);
                assert!(rects[0].left >= 0 && rects.last().unwrap().right <= width);
                let gaps: Vec<i32> = rects.windows(2).map(|r| r[1].left - r[0].right).collect();
                assert!(gaps.iter().all(|&g| g >= 0), "겹침: {gaps:?}");
                assert!(gaps.iter().any(|&g| g >= px(DRAG_GAP)), "끌 자리 없음: {gaps:?}");
            }
        }
    }
}
