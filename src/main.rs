// key2gksrmf — Win32 트레이 앱 진입점
// 트레이 아이콘 상주, 에디터 창, 실시간 한글 변환

#![windows_subsystem = "windows"]
// 단일 스레드 Win32 앱 특성상 전역 mutable static은 unsafe 블록 안에서만 접근한다
#![allow(static_mut_refs)]

mod app_info;
mod canvas_export;
mod canvas_window;
mod config_store;
mod drawing;
mod editor_window;
mod font_manager;
mod hangul_engine;
mod input_controller;
mod en_ko;
mod ja_ko;
mod korean;
mod lens_window;
mod pen_popup;
mod screen_ocr;
mod startup_registry;
mod system_theme;
mod tray_manager;
mod volume_keys;
mod window_opacity;

use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE},
            Gdi::*,
        },
        System::{
            DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
            LibraryLoader::GetModuleHandleW,
            Memory::{GlobalLock, GlobalUnlock},
            SystemInformation::GetTickCount,
            Threading::CreateMutexW,
        },
        UI::{
            HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow},
            Input::KeyboardAndMouse::{
                GetDoubleClickTime, GetKeyState, RegisterHotKey, SetFocus, UnregisterHotKey,
                MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VIRTUAL_KEY, VK_CONTROL, VK_SHIFT,
            },
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
};

use config_store::ThemeMode;
use input_controller::{InputController, InputMode, KeyEvent, KeyResult};
use tray_manager::{
    IDM_ABOUT, IDM_ALWAYS_ON_TOP, IDM_EXIT, IDM_GLOBAL_HOTKEY, IDM_START_WITH_WINDOWS,
    IDM_THEME_DARK, IDM_THEME_LIGHT, IDM_THEME_SYSTEM, IDM_TOGGLE_WINDOW, IDM_VOLUME_KEYS,
    IDM_WORD_WRAP, NIN_KEYSELECT, WM_TRAY,
};

// EditControl 메시지 상수 (windows 크레이트 미노출)
const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;
const EM_SCROLLCARET: u32 = 0x00B7;
const VK_F1: u32 = 0x70;
const VK_F2: u32 = 0x71;
const EN_VSCROLL_RAW: u16 = 0x0602;
const WM_DWMCOLORIZATIONCOLORCHANGED_RAW: u32 = 0x0320;
const DWMWA_USE_IMMERSIVE_DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);
// 전역 단축키 (Ctrl+Alt+Shift+G 창 열기)
const HOTKEY_ID_OPEN: i32 = 1;
// 트레이 클릭 직전까지 창이 활성 상태였다고 볼 시간 (ms)
const TRAY_TOGGLE_ACTIVE_WINDOW_MS: u32 = 500;
// 앱을 열 때 에디터에 미리 만들어 둘 줄 수 (거터에 1~N번이 보이도록)
const INITIAL_BLANK_LINES: usize = 10;

// 전역 상태 (Win32 콜백에서 접근하기 위해 전역으로 관리)
static mut G_HWND_MAIN: HWND = HWND(0 as _);
static mut G_HWND_EDIT: HWND = HWND(0 as _);
static mut G_HWND_GUTTER: HWND = HWND(0 as _);
static mut G_HWND_TOOLBAR: HWND = HWND(0 as _);
static mut G_HWND_CANVAS: HWND = HWND(0 as _);
// 그림판 모드인지 (아니면 텍스트 에디터). 저장하지 않으며 앱은 항상 에디터로 시작한다.
static mut G_DRAWING: bool = false;
// 테두리를 끌어 창 크기를 바꾸는 중인지 (WM_SIZING ~ WM_EXITSIZEMOVE)
static mut G_BORDER_SIZING: bool = false;
static mut G_CONFIG: Option<config_store::AppConfig> = None;
static mut G_NOTIFY_ICON_DATA: Option<NOTIFYICONDATAW> = None;
static mut G_EMBEDDED_FONT: Option<font_manager::EmbeddedFont> = None;
static mut G_SINGLE_INSTANCE_MUTEX: Option<HANDLE> = None;
// WM_SETICON으로 넣은 창 아이콘 (작은, 큰). 교체 시 이전 것을 해제한다.
static mut G_WINDOW_ICONS: (HICON, HICON) = (HICON(0 as _), HICON(0 as _));
// 탐색기 재시작 알림 메시지 ID
static mut G_WM_TASKBAR_CREATED: u32 = 0;
// 트레이 클릭 토글 판정용 시각 (GetTickCount)
static mut G_LAST_DEACTIVATE_TICK: u32 = 0;
static mut G_LAST_TRAY_SHOW_TICK: u32 = 0;

// 물리키 기반 조합 상태 (모드·조합 추적·WM_CHAR 억제)
static mut G_INPUT: Option<InputController> = None;

// 에디터 컨트롤의 원본 WndProc 보관용
static mut G_ORIG_EDIT_PROC: WNDPROC = None;

unsafe fn input() -> &'static mut InputController {
    G_INPUT.get_or_insert_with(InputController::new)
}

unsafe fn get_selection(hwnd: HWND) -> (u32, u32) {
    let mut start = 0u32;
    let mut end = 0u32;
    SendMessageW(
        hwnd,
        EM_GETSEL,
        WPARAM(&mut start as *mut _ as usize),
        LPARAM(&mut end as *mut _ as isize),
    );
    (start, end)
}

unsafe fn set_selection(hwnd: HWND, start: u32, end: u32) {
    SendMessageW(hwnd, EM_SETSEL, WPARAM(start as usize), LPARAM(end as isize));
}

unsafe fn commit_composition() {
    input().commit();
}

/// 입력 모드·그림판·설정 상태를 상단바에 반영한다.
unsafe fn sync_toolbar() {
    let han = input().mode() == InputMode::Han;
    let drawing = G_DRAWING;
    let tool = canvas_window::tool();
    let lens = lens_window::is_enabled();
    let flags = match G_CONFIG.as_ref() {
        Some(c) => editor_window::ToolbarFlags {
            han,
            drawing,
            tool,
            pen_color: pen_color(c),
            pen_width: c.pen_width,
            lens,
            tabs: c.show_tabs,
            newlines: c.show_newlines,
            wrap: c.word_wrap,
            topmost: c.always_on_top,
            transparency: c.transparency,
        },
        None => editor_window::ToolbarFlags {
            han,
            drawing,
            tool,
            pen_color: COLORREF(0),
            pen_width: 1,
            lens,
            tabs: false,
            newlines: false,
            wrap: true,
            topmost: false,
            transparency: 0,
        },
    };
    editor_window::toolbar_set_state(flags);
}

// ---------- 그림판 ----------

fn pen_color(cfg: &config_store::AppConfig) -> COLORREF {
    COLORREF(config_store::parse_hex_color(&cfg.pen_color).unwrap_or(0))
}

/// 설정의 펜 색·굵기를 현재 DPI로 캔버스에 반영한다.
unsafe fn apply_pen() {
    if let Some(cfg) = G_CONFIG.as_ref() {
        canvas_window::set_pen(pen_color(cfg).0, editor_window::px(cfg.pen_width as i32));
    }
}

unsafe fn on_pen_change(color: COLORREF, width: u8) {
    let Some(cfg) = G_CONFIG.as_mut() else {
        return;
    };
    cfg.pen_color = config_store::format_hex_color(color.0);
    cfg.pen_width = width;
    config_store::save(cfg);
    apply_pen();
    set_tool(canvas_window::Tool::Pen);
}

unsafe fn set_tool(tool: canvas_window::Tool) {
    canvas_window::set_tool(tool);
    sync_toolbar();
}

/// 텍스트 에디터 ↔ 그림판. 글과 그림은 숨겨질 뿐 그대로 남는다.
unsafe fn toggle_drawing_mode() {
    if G_HWND_CANVAS == HWND(0 as _) {
        return;
    }
    commit_composition();
    G_DRAWING = !G_DRAWING;
    if G_DRAWING {
        lens_window::disable();
    }
    let (editor, canvas) = if G_DRAWING { (SW_HIDE, SW_SHOW) } else { (SW_SHOW, SW_HIDE) };
    let _ = ShowWindow(G_HWND_CANVAS, canvas);
    let _ = ShowWindow(G_HWND_GUTTER, editor);
    let _ = ShowWindow(G_HWND_EDIT, editor);
    canvas_window::sync(false);
    sync_toolbar();
    focus_editor();
}

// ---------- 번역 렌즈 ----------

/// 투명도 버튼 아래에 슬라이더를 연다 (열려 있으면 닫는다).
unsafe fn toggle_opacity_slider(hwnd: HWND) {
    let current = G_CONFIG.as_ref().map_or(0, |c| c.transparency);
    window_opacity::toggle_slider(hwnd, editor_window::opacity_button_screen_rect(), current, on_slider_change);
}

unsafe fn toggle_lens(hwnd: HWND) {
    if lens_window::is_enabled() {
        lens_window::disable();
        sync_toolbar();
        return;
    }
    if !screen_ocr::is_available() {
        let app_name = app_info::to_wide(app_info::APP_NAME);
        MessageBoxW(
            hwnd,
            w!("일본어나 영어 글자 인식이 설치되어 있지 않습니다.\n\nWindows 설정 > 시간 및 언어 > 언어 및 지역에서 일본어(영어도 읽습니다)나 영어를 추가하고 '광학 문자 인식'이 설치됐는지 확인한 뒤 다시 켜 주세요."),
            PCWSTR(app_name.as_ptr()),
            MB_ICONINFORMATION | MB_OK,
        );
        return;
    }
    lens_window::enable(hwnd);
    sync_toolbar();
    // 불투명하면 뒤의 글이 보이지 않으므로 바로 조절할 수 있게 한다
    if G_CONFIG.as_ref().is_some_and(|c| c.transparency == 0) {
        toggle_opacity_slider(hwnd);
    }
}

/// 설정의 탭·개행 표시 여부를 에디터에 반영한다.
unsafe fn apply_whitespace_marks() {
    let (tabs, newlines) = G_CONFIG
        .as_ref()
        .map_or((false, false), |c| (c.show_tabs, c.show_newlines));
    editor_window::set_whitespace_marks(G_HWND_EDIT, tabs, newlines);
}

/// 상단바 `→`(탭)·`↵`(개행) 버튼: 표시를 켜고 끄고 설정에 저장한다.
unsafe fn toggle_whitespace_mark(newlines: bool) {
    let Some(cfg) = G_CONFIG.as_mut() else {
        return;
    };
    if newlines {
        cfg.show_newlines = !cfg.show_newlines;
    } else {
        cfg.show_tabs = !cfg.show_tabs;
    }
    config_store::save(cfg);
    apply_whitespace_marks();
    sync_toolbar();
    focus_editor();
}

unsafe fn get_edit_text(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd) as usize;
    if len == 0 {
        return String::new();
    }
    let mut buf: Vec<u16> = vec![0u16; len + 1];
    GetWindowTextW(hwnd, &mut buf);
    buf.truncate(len);
    String::from_utf16_lossy(&buf)
}

unsafe fn set_edit_text(hwnd: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
}

unsafe fn subclass_edit_control(hwnd: HWND) {
    G_ORIG_EDIT_PROC = std::mem::transmute(SetWindowLongPtrW(
        hwnd,
        GWLP_WNDPROC,
        edit_proc as *const () as isize,
    ));
}

unsafe fn apply_font_to_edit(hwnd: HWND) {
    if let Some(font) = G_EMBEDDED_FONT.as_ref() {
        font_manager::apply_font_to_control(hwnd, font.hfont());
    }
    // 탭 너비는 폰트 기준으로 환산하므로 폰트를 바꿀 때마다 다시 맞춘다
    editor_window::apply_tab_width(hwnd);
}

unsafe fn relayout(hwnd: HWND) {
    let mut rect = RECT::default();
    GetClientRect(hwnd, &mut rect).ok();
    editor_window::resize_editor_controls(
        G_HWND_TOOLBAR,
        G_HWND_GUTTER,
        G_HWND_EDIT,
        G_HWND_CANVAS,
        rect.right,
        rect.bottom,
    );
    canvas_window::sync(false);
}

/// Wrap 토글: ES_AUTOHSCROLL은 생성 후 변경 불가하므로 EDIT를 재생성한다.
unsafe fn toggle_word_wrap(hwnd: HWND) {
    commit_composition();

    let Some(cfg) = G_CONFIG.as_mut() else {
        return;
    };
    cfg.word_wrap = !cfg.word_wrap;
    let word_wrap = cfg.word_wrap;
    config_store::save(cfg);
    sync_toolbar();

    if G_HWND_EDIT == HWND(0 as _) {
        return;
    }

    let old_text = get_edit_text(G_HWND_EDIT);
    let (sel_start, sel_end) = get_selection(G_HWND_EDIT);

    let _ = DestroyWindow(G_HWND_EDIT);
    G_HWND_EDIT = HWND(0 as _);
    G_ORIG_EDIT_PROC = None;

    let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap().into();
    let mut rect = RECT::default();
    GetClientRect(hwnd, &mut rect).ok();
    let edit_w = (rect.right - editor_window::gutter_width()).max(1);
    let edit_h = (rect.bottom - editor_window::toolbar_height()).max(1);

    G_HWND_EDIT = editor_window::create_edit_control(hwnd, hinstance, word_wrap, edit_w, edit_h);
    if G_DRAWING {
        // 트레이 메뉴로 바꾼 경우: 새 EDIT가 그림판을 덮지 않게 한다
        let _ = ShowWindow(G_HWND_EDIT, SW_HIDE);
    }
    subclass_edit_control(G_HWND_EDIT);
    apply_font_to_edit(G_HWND_EDIT);
    set_edit_text(G_HWND_EDIT, &old_text);
    set_selection(G_HWND_EDIT, sel_start, sel_end);
    // 재생성 직후 스크롤이 맨 위로 가므로 캐럿이 보이는 위치로 복원
    SendMessageW(G_HWND_EDIT, EM_SCROLLCARET, WPARAM(0), LPARAM(0));
    editor_window::set_gutter_target(G_HWND_EDIT);

    relayout(hwnd);
    focus_editor();
}

unsafe fn handle_alt_z_word_wrap(hwnd: HWND) -> bool {
    toggle_word_wrap(hwnd);
    input().suppress_next_char();
    true
}

unsafe fn register_open_hotkey(hwnd: HWND) -> bool {
    RegisterHotKey(
        hwnd,
        HOTKEY_ID_OPEN,
        MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
        'G' as u32,
    )
    .is_ok()
}

unsafe fn toggle_global_hotkey(hwnd: HWND) {
    let cfg = G_CONFIG.as_mut().unwrap();
    if cfg.global_hotkey_open {
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID_OPEN);
        cfg.global_hotkey_open = false;
        config_store::save(cfg);
    } else if register_open_hotkey(hwnd) {
        cfg.global_hotkey_open = true;
        config_store::save(cfg);
    } else {
        // 다른 앱이 같은 조합을 선점한 경우
        let app_name = app_info::to_wide(app_info::APP_NAME);
        let message = app_info::to_wide(&format!(
            "전역 단축키({})를 등록하지 못했습니다.\n다른 프로그램이 이미 사용 중일 수 있습니다.",
            app_info::SHORTCUT_OPEN_WINDOW
        ));
        MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            PCWSTR(app_name.as_ptr()),
            MB_ICONWARNING | MB_OK,
        );
    }
}

unsafe fn toggle_volume_keys(hwnd: HWND) {
    let cfg = G_CONFIG.as_mut().unwrap();
    if cfg.volume_keys {
        volume_keys::disable();
        cfg.volume_keys = false;
    } else if volume_keys::enable(hwnd) {
        cfg.volume_keys = true;
    } else {
        let app_name = app_info::to_wide(app_info::APP_NAME);
        MessageBoxW(
            None,
            w!("볼륨 키를 켜지 못했습니다."),
            PCWSTR(app_name.as_ptr()),
            MB_ICONWARNING | MB_OK,
        );
        return;
    }
    config_store::save(cfg);
}

unsafe fn set_input_mode(mode: InputMode) {
    input().set_mode(mode);
    sync_toolbar();
}

/// 지금 보이는 작업 창 (에디터 또는 그림판)
unsafe fn active_view() -> HWND {
    if G_DRAWING {
        G_HWND_CANVAS
    } else {
        G_HWND_EDIT
    }
}

/// 에디터(그림판 모드면 캔버스)에 포커스를 준다.
unsafe fn focus_editor() {
    let view = active_view();
    if view != HWND(0 as _) {
        let _ = SetFocus(view);
    }
}

unsafe fn toggle_input_mode_and_focus_editor() {
    input().toggle_mode();
    sync_toolbar();
    focus_editor();
}

unsafe fn cleanup_embedded_font() {
    if let Some(font) = G_EMBEDDED_FONT.take() {
        font_manager::cleanup_embedded_font(font);
    }
}

unsafe fn focus_existing_instance() {
    let class_name = app_info::to_wide(app_info::APP_WINDOW_CLASS);
    if let Ok(hwnd) = FindWindowW(PCWSTR(class_name.as_ptr()), None) {
        if hwnd != HWND(0 as _) {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

unsafe fn cleanup_single_instance_mutex() {
    if let Some(mutex) = G_SINGLE_INSTANCE_MUTEX.take() {
        let _ = CloseHandle(mutex);
    }
}

unsafe fn acquire_single_instance() -> bool {
    let mutex_name = app_info::to_wide(app_info::APP_MUTEX_NAME);
    let mutex = match CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) {
        Ok(mutex) => mutex,
        Err(_) => {
            // mutex 생성 실패 시 앱 사용성 저하를 막기 위해 단일 실행 가드는 건너뛴다.
            return true;
        }
    };

    let already_exists = GetLastError() == ERROR_ALREADY_EXISTS;
    G_SINGLE_INSTANCE_MUTEX = Some(mutex);

    if already_exists {
        focus_existing_instance();
        cleanup_single_instance_mutex();
        return false;
    }
    true
}

// ---------- 테마·아이콘 ----------

unsafe fn set_dark_title_bar(hwnd: HWND, dark: bool) {
    let value = BOOL::from(dark);
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &value as *const BOOL as *const core::ffi::c_void,
        std::mem::size_of::<BOOL>() as u32,
    );
}

/// 상단바 배경에 맞는 '나' 아이콘(작은·큰)을 현재 DPI 크기로 창과 상단바에 설정한다.
unsafe fn apply_window_icons(hwnd: HWND) {
    let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap().into();
    let (small, big) = tray_manager::load_window_icons(hinstance, editor_window::dpi(), editor_window::theme().dark);
    SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(small.0 as isize));
    SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(big.0 as isize));
    editor_window::set_app_icon(small);
    let (old_small, old_big) = std::mem::replace(&mut G_WINDOW_ICONS, (small, big));
    for icon in [old_small, old_big] {
        if icon != HICON(0 as _) {
            let _ = DestroyIcon(icon);
        }
    }
}

/// 고른 테마(또는 Windows 라이트/다크)와 강조색에 맞춰 창 전체를 다시 칠한다.
unsafe fn apply_theme(hwnd: HWND) {
    let Some(cfg) = G_CONFIG.as_ref() else {
        return;
    };
    let dark = system_theme::is_dark(cfg.theme);
    editor_window::init_theme(cfg, dark, system_theme::control_accent_color(dark));
    // 스크롤바·메뉴가 새 테마로 그려지도록 컨트롤 테마보다 먼저 바꾼다
    system_theme::apply_menu_theme(cfg.theme);
    set_dark_title_bar(hwnd, dark);
    apply_window_icons(hwnd);
    if let Some(nid) = G_NOTIFY_ICON_DATA.as_mut() {
        let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        tray_manager::refresh_tray_icon(nid, hinstance);
    }
    editor_window::apply_control_theme(G_HWND_EDIT);
    // 컨트롤 테마를 바꾸면 EDIT가 포맷 영역을 다시 계산해 여백이 사라진다
    editor_window::apply_editor_padding(G_HWND_EDIT);
    editor_window::refresh_toolbar_theme();
    window_opacity::refresh_slider_theme();
    lens_window::reset();
    let _ = RedrawWindow(
        hwnd,
        None,
        None,
        RDW_ERASE | RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME,
    );
}

/// 모니터 DPI가 바뀌면 폰트·아이콘·치수를 새 배율로 다시 만든다.
unsafe fn apply_dpi_change(hwnd: HWND, dpi: u32, suggested: &RECT) {
    editor_window::set_dpi(dpi);
    if let Some(font) = G_EMBEDDED_FONT.as_mut() {
        if let Some(old) = font.recreate_for_dpi(dpi) {
            apply_font_to_edit(G_HWND_EDIT);
            let _ = DeleteObject(HGDIOBJ(old.0));
        }
    }
    editor_window::refresh_toolbar_fonts();
    canvas_window::refresh_dpi();
    apply_pen();
    apply_window_icons(hwnd);
    let _ = SetWindowPos(
        hwnd,
        None,
        suggested.left,
        suggested.top,
        suggested.right - suggested.left,
        suggested.bottom - suggested.top,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
    relayout(hwnd);
    editor_window::invalidate_gutter();
}

// ---------- 트레이 ----------

unsafe fn hide_window(hwnd: HWND) {
    save_window_bounds(hwnd);
    let _ = ShowWindow(hwnd, SW_HIDE);
}

unsafe fn show_window(hwnd: HWND) {
    tray_manager::show_or_focus_window(hwnd, active_view());
    G_LAST_TRAY_SHOW_TICK = GetTickCount();
}

/// 트레이 아이콘 클릭: 창이 앞에 있었으면 숨기고, 아니면 앞으로 가져온다.
unsafe fn tray_toggle_window(hwnd: HWND) {
    let now = GetTickCount();
    let visible = IsWindowVisible(hwnd).as_bool();
    // 트레이를 누르는 순간 작업 표시줄로 활성이 넘어가므로 직전 비활성 시각으로 판단한다
    let was_active = GetForegroundWindow() == hwnd
        || now.wrapping_sub(G_LAST_DEACTIVATE_TICK) < TRAY_TOGGLE_ACTIVE_WINDOW_MS;
    // 더블클릭의 두 번째 클릭이 방금 연 창을 다시 숨기지 않도록
    let just_shown = now.wrapping_sub(G_LAST_TRAY_SHOW_TICK) < GetDoubleClickTime();
    if visible && was_active && !just_shown {
        hide_window(hwnd);
    } else {
        show_window(hwnd);
    }
}

fn main() {
    unsafe { run() }
}

unsafe extern "system" fn owner_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn run() {
    if !acquire_single_instance() {
        return;
    }

    let cfg = config_store::load();
    startup_registry::sync_on_startup(cfg.start_with_windows);
    G_CONFIG = Some(cfg.clone());
    let dark = system_theme::is_dark(cfg.theme);
    editor_window::init_theme(&cfg, dark, system_theme::control_accent_color(dark));
    G_WM_TASKBAR_CREATED = RegisterWindowMessageW(w!("TaskbarCreated"));
    system_theme::apply_menu_theme(cfg.theme);

    let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap().into();

    let owner_class_name = app_info::to_wide(app_info::APP_OWNER_WINDOW_CLASS);
    let owner_title = app_info::to_wide(app_info::APP_NAME);
    let owner_wc = WNDCLASSW {
        lpfnWndProc: Some(owner_wnd_proc),
        hInstance: hinstance,
        lpszClassName: PCWSTR(owner_class_name.as_ptr()),
        ..Default::default()
    };
    RegisterClassW(&owner_wc);

    // 작업 표시줄 숨김을 위해 실제 창의 owner로만 쓰는 보이지 않는 창
    let hwnd_owner = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(owner_class_name.as_ptr()),
        PCWSTR(owner_title.as_ptr()),
        WS_OVERLAPPED,
        0,
        0,
        0,
        0,
        None,
        None,
        hinstance,
        None,
    )
    .unwrap();

    let class_name = app_info::to_wide(app_info::APP_WINDOW_CLASS);
    let window_title = app_info::to_wide(&app_info::window_title());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance,
        lpszClassName: PCWSTR(class_name.as_ptr()),
        // 창 아이콘은 생성 후 테마·DPI에 맞춰 WM_SETICON으로 다시 넣는다
        hIcon: LoadIconW(hinstance, PCWSTR(tray_manager::IDI_GKSRMF_LIGHT as *const u16))
            .unwrap_or_default(),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap(),
        ..Default::default()
    };
    RegisterClassW(&wc);

    // WS_VSCROLL은 에디터 컨트롤에 내장되어 있으므로 메인 창에는 불필요
    // 캡션은 WM_NCCALCSIZE에서 없애지만 그림자·둥근 모서리·시스템 메뉴를 위해 스타일은 남긴다
    // WS_CLIPCHILDREN: 부모 WM_PAINT가 자식 컨트롤을 덮어 그리지 않도록
    let style = (WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN) & !WS_MINIMIZEBOX & !WS_MAXIMIZEBOX;
    let ex_style = if cfg.always_on_top {
        WS_EX_TOPMOST
    } else {
        WINDOW_EX_STYLE(0)
    };

    let mut start_x = cfg.window.x.unwrap_or(CW_USEDEFAULT);
    let mut start_y = cfg.window.y.unwrap_or(CW_USEDEFAULT);

    // 저장된 좌표가 유효한 모니터 화면 내에 있는지 확인 (듀얼 모니터 해제 시 화면 이탈 방지)
    if start_x != CW_USEDEFAULT && start_y != CW_USEDEFAULT {
        let pt = POINT { x: start_x, y: start_y };
        let hmonitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONULL);
        if hmonitor.is_invalid() {
            start_x = CW_USEDEFAULT;
            start_y = CW_USEDEFAULT;
        }
    }

    // 상단바 컨트롤이 들어갈 수 있는 최소 외곽 크기로 클램프
    let (min_win_w, min_win_h) = min_window_size(style, ex_style);
    let start_w = cfg.window.width.max(min_win_w);
    let start_h = cfg.window.height.max(min_win_h);

    let hwnd = CreateWindowExW(
        ex_style,
        PCWSTR(class_name.as_ptr()),
        PCWSTR(window_title.as_ptr()),
        style,
        start_x,
        start_y,
        start_w,
        start_h,
        hwnd_owner,
        None,
        hinstance,
        None,
    )
    .unwrap();

    G_HWND_MAIN = hwnd;
    set_dark_title_bar(hwnd, dark);
    apply_window_icons(hwnd);

    // 설정에 따라 전역 단축키 등록 (실패 시 조용히 설정 원복)
    if cfg.global_hotkey_open && !register_open_hotkey(hwnd) {
        if let Some(c) = G_CONFIG.as_mut() {
            c.global_hotkey_open = false;
            config_store::save(c);
        }
    }
    if cfg.volume_keys && !volume_keys::enable(hwnd) {
        if let Some(c) = G_CONFIG.as_mut() {
            c.volume_keys = false;
            config_store::save(c);
        }
    }

    G_NOTIFY_ICON_DATA = Some(tray_manager::register_tray_icon(
        hwnd,
        hinstance,
        &app_info::window_title(),
    ));

    // 최초 실행 시에도 바로 입력할 수 있게 창을 띄운다
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    if G_HWND_EDIT != HWND(0 as _) {
        let _ = SetFocus(G_HWND_EDIT);
    }

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        if window_opacity::pre_translate(&msg) {
            continue;
        }
        // F1(한/영 전환)은 포커스 위치와 상관없이 여기서 한 번만 처리한다 (그림판에서는 쓰지 않는다)
        if msg.message == WM_KEYDOWN && msg.wParam.0 as u32 == VK_F1 && !G_DRAWING {
            toggle_input_mode_and_focus_editor();
            continue;
        }
        if msg.message == WM_KEYDOWN && msg.wParam.0 as u32 == VK_F2 && !G_DRAWING {
            // 누르고 있을 때의 반복 입력은 무시한다
            if msg.lParam.0 & (1 << 30) == 0 {
                toggle_lens(hwnd);
            }
            continue;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    cleanup_single_instance_mutex();
}

/// 상단바가 깨지지 않는 최소 외곽 창 크기 (클라이언트 min + 좌·우·아래 테두리). 캡션은 없다.
unsafe fn min_window_size(style: WINDOW_STYLE, ex_style: WINDOW_EX_STYLE) -> (i32, i32) {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: editor_window::min_client_width(),
        bottom: editor_window::min_client_height(),
    };
    let _ = AdjustWindowRectExForDpi(&mut rc, style, false, ex_style, editor_window::dpi());
    ((rc.right - rc.left).max(1), rc.bottom.max(1))
}

/// 상단바의 버튼 밖 영역을 제목 표시줄처럼 다룬다: 맨 위 띠는 크기 조절, 나머지는 창 이동.
/// 상단바 밖이면 None.
unsafe fn caption_hit_test(hwnd: HWND, lparam: LPARAM) -> Option<u32> {
    let mut pt = POINT {
        x: (lparam.0 & 0xFFFF) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    };
    let _ = ScreenToClient(hwnd, &mut pt);
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    if pt.x < 0 || pt.x >= client.right || pt.y < 0 || pt.y >= editor_window::toolbar_height() {
        return None;
    }
    let band = editor_window::top_resize_band();
    Some(if pt.y >= band {
        HTCAPTION
    } else if pt.x < band {
        HTTOPLEFT
    } else if pt.x >= client.right - band {
        HTTOPRIGHT
    } else {
        HTTOP
    })
}

/// 창의 위치·크기·표시 여부가 바뀌었는지 (순서만 바뀐 것은 제외)
fn moved_or_hidden(pos: &WINDOWPOS) -> bool {
    let unchanged = SWP_NOMOVE | SWP_NOSIZE;
    pos.flags & unchanged != unchanged || pos.flags & (SWP_HIDEWINDOW | SWP_SHOWWINDOW) != SET_WINDOW_POS_FLAGS(0)
}

/// 창 위치·크기를 설정에 저장한다. 시작 시 `CreateWindowExW`에 그대로 넘기므로 화면 좌표로 저장한다.
/// (`GetWindowPlacement`의 `rcNormalPosition`은 작업 영역 기준 좌표라 작업 표시줄 위치에 따라 어긋난다)
unsafe fn save_window_bounds(hwnd: HWND) {
    let mut rect = RECT::default();
    if IsIconic(hwnd).as_bool() {
        // 최소화 중이면 화면 좌표가 의미 없으므로 복원 위치를 쓴다
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if GetWindowPlacement(hwnd, &mut wp).is_err() {
            return;
        }
        rect = wp.rcNormalPosition;
    } else if GetWindowRect(hwnd, &mut rect).is_err() {
        return;
    }
    if let Some(cfg) = G_CONFIG.as_mut() {
        cfg.window.x = Some(rect.left);
        cfg.window.y = Some(rect.top);
        cfg.window.width = rect.right - rect.left;
        cfg.window.height = rect.bottom - rect.top;
        config_store::save(cfg);
    }
}

unsafe fn set_theme_mode(hwnd: HWND, mode: ThemeMode) {
    let Some(cfg) = G_CONFIG.as_mut() else {
        return;
    };
    if cfg.theme == mode {
        return;
    }
    cfg.theme = mode;
    config_store::save(cfg);
    apply_theme(hwnd);
}

unsafe fn toggle_always_on_top(hwnd: HWND) {
    let cfg = G_CONFIG.as_mut().unwrap();
    cfg.always_on_top = !cfg.always_on_top;
    config_store::save(cfg);
    editor_window::apply_always_on_top(hwnd, cfg.always_on_top);
    sync_toolbar();
}

/// 투명도(%)를 바꾼다. 슬라이더를 끄는 동안에는 `save` 없이 미리보기만 한다.
unsafe fn set_transparency(hwnd: HWND, transparency: u8, save: bool) {
    let Some(cfg) = G_CONFIG.as_mut() else {
        return;
    };
    let transparency = transparency.min(config_store::MAX_TRANSPARENCY);
    cfg.transparency = transparency;
    if save {
        config_store::save(cfg);
    }
    window_opacity::apply(hwnd, transparency);
    canvas_window::set_translucent(transparency > 0);
    sync_toolbar();
}

unsafe fn on_slider_change(transparency: u8, commit: bool) {
    set_transparency(G_HWND_MAIN, transparency, commit);
}

unsafe fn toggle_start_with_windows() {
    let cfg = G_CONFIG.as_mut().unwrap();
    cfg.start_with_windows = !cfg.start_with_windows;

    let ok = if cfg.start_with_windows {
        startup_registry::register()
    } else {
        startup_registry::unregister()
    };

    if ok {
        config_store::save(cfg);
    } else {
        // 실패 시 상태 원복
        cfg.start_with_windows = !cfg.start_with_windows;
        let app_name = app_info::to_wide(app_info::APP_NAME);
        MessageBoxW(
            None,
            w!("시작 프로그램 레지스트리 설정에 실패했습니다."),
            PCWSTR(app_name.as_ptr()),
            MB_ICONERROR | MB_OK,
        );
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 탐색기가 다시 시작되면 트레이 아이콘을 다시 등록한다
    if G_WM_TASKBAR_CREATED != 0 && msg == G_WM_TASKBAR_CREATED {
        if let Some(nid) = G_NOTIFY_ICON_DATA.as_ref() {
            tray_manager::re_add_tray_icon(nid);
        }
        return LRESULT(0);
    }

    match msg {
        WM_SYSKEYDOWN => {
            if wparam.0 as u32 == 'Z' as u32 && !G_DRAWING {
                handle_alt_z_word_wrap(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_SYSCHAR => {
            // Alt+Z 메뉴 비프음 억제
            if wparam.0 as u32 == 'z' as u32 && input().take_suppress() {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                G_LAST_DEACTIVATE_TICK = GetTickCount();
            } else {
                // Alt+Tab 등으로 창이 활성화되면 바로 타이핑할 수 있게 에디터에 포커스
                focus_editor();
            }
            LRESULT(0)
        }

        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            let theme = editor_window::theme();
            let _ = SetTextColor(hdc, theme.text);
            let _ = SetBkColor(hdc, theme.editor_bg);
            LRESULT(editor_window::editor_bg_brush().0 as isize)
        }

        WM_PAINT => {
            // 자식(상단바·거터·에디터)이 클라이언트를 모두 덮는다. 틈이 보일 때만 에디터 배경으로 칠한다.
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            FillRect(hdc, &ps.rcPaint, editor_window::editor_bg_brush());
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }

        WM_ERASEBKGND => LRESULT(1),

        WM_CREATE => {
            editor_window::set_dpi(GetDpiForWindow(hwnd));
            // 상단바가 Pretendard로 '한'을 그리므로 컨트롤보다 먼저 내장 폰트를 등록한다
            G_EMBEDDED_FONT = font_manager::load_embedded_font(editor_window::dpi());

            let word_wrap = G_CONFIG
                .as_ref()
                .map(|cfg| cfg.word_wrap)
                .unwrap_or(true);
            let controls = editor_window::create_editor_controls(hwnd, word_wrap);
            G_HWND_TOOLBAR = controls.hwnd_toolbar;
            G_HWND_GUTTER = controls.hwnd_gutter;
            G_HWND_EDIT = controls.hwnd_edit;
            G_HWND_CANVAS = canvas_window::create(hwnd);
            apply_pen();

            // Edit 컨트롤 Subclassing (물리키 → 한글 조합)
            subclass_edit_control(G_HWND_EDIT);

            input().set_mode(InputMode::Han);
            sync_toolbar();

            if let Some(cfg) = G_CONFIG.as_ref() {
                if cfg.always_on_top {
                    editor_window::apply_always_on_top(hwnd, true);
                }
                window_opacity::apply(hwnd, cfg.transparency);
                canvas_window::set_translucent(cfg.transparency > 0);
            }

            apply_font_to_edit(G_HWND_EDIT);
            editor_window::apply_editor_padding(G_HWND_EDIT);
            // 시작 시 거터에 1~10번이 보이도록 빈 줄 10개로 연다 (캐럿은 1행 맨 앞)
            set_edit_text(G_HWND_EDIT, &"\r\n".repeat(INITIAL_BLANK_LINES - 1));
            set_selection(G_HWND_EDIT, 0, 0);
            apply_whitespace_marks();
            editor_window::invalidate_gutter();
            LRESULT(0)
        }

        WM_NCCALCSIZE => {
            // 좌·우·아래 테두리만 남기고 캡션 자리까지 클라이언트로 쓴다 (lparam 맨 앞은 항상 RECT)
            let rect = lparam.0 as *mut RECT;
            let top = (*rect).top;
            let result = DefWindowProcW(hwnd, msg, wparam, lparam);
            (*rect).top = top;
            result
        }

        WM_NCHITTEST => match caption_hit_test(hwnd, lparam) {
            Some(hit) => LRESULT(hit as isize),
            None => DefWindowProcW(hwnd, msg, wparam, lparam),
        },

        WM_SIZING => {
            G_BORDER_SIZING = true;
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_WINDOWPOSCHANGED => {
            // 기본 처리가 WM_SIZE를 보내 자식 창을 배치한 다음 잉크 오버레이를 맞춘다
            let result = DefWindowProcW(hwnd, msg, wparam, lparam);
            canvas_window::sync(G_BORDER_SIZING);
            if moved_or_hidden(&*(lparam.0 as *const WINDOWPOS)) {
                lens_window::reset();
            }
            result
        }

        WM_EXITSIZEMOVE => {
            G_BORDER_SIZING = false;
            // 이동·크기 조절이 끝날 때마다 저장한다. PC 종료·강제 종료처럼 저장할 기회가 없어도 위치가 남는다
            save_window_bounds(hwnd);
            LRESULT(0)
        }

        WM_ENDSESSION => {
            // Windows 종료·재시작·로그오프: WM_DESTROY 없이 프로세스가 끝나므로 여기서 저장한다
            if wparam.0 != 0 {
                save_window_bounds(hwnd);
            }
            LRESULT(0)
        }

        WM_GETMINMAXINFO => {
            // 상단바(한/A + Wrap + 항상 위)가 겹치지 않는 최소 트랙 크기
            let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
            let ex_style = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
            let (min_w, min_h) = min_window_size(style, ex_style);
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            mmi.ptMinTrackSize.x = min_w;
            mmi.ptMinTrackSize.y = min_h;
            LRESULT(0)
        }

        WM_SIZE => {
            // 최소화 중에는 레이아웃하지 않는다
            if wparam.0 as u32 == SIZE_MINIMIZED {
                return LRESULT(0);
            }
            let w = (lparam.0 & 0xFFFF) as i32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as i32;
            editor_window::resize_editor_controls(
                G_HWND_TOOLBAR,
                G_HWND_GUTTER,
                G_HWND_EDIT,
                G_HWND_CANVAS,
                w,
                h,
            );
            LRESULT(0)
        }

        WM_DPICHANGED => {
            let dpi = (wparam.0 & 0xFFFF) as u32;
            let suggested = &*(lparam.0 as *const RECT);
            apply_dpi_change(hwnd, dpi, suggested);
            LRESULT(0)
        }

        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID_OPEN {
                show_window(hwnd);
            }
            LRESULT(0)
        }

        volume_keys::WM_VOLUME_STEP => {
            volume_keys::step(hwnd, wparam);
            LRESULT(0)
        }

        WM_COMMAND => {
            let notif = (wparam.0 >> 16) as u16;
            let ctrl_id = (wparam.0 & 0xFFFF) as u16;

            if lparam.0 as isize == G_HWND_EDIT.0 as isize {
                // 텍스트 변경·세로 스크롤 시 행 번호 거터 갱신
                if notif == EN_CHANGE as u16 || notif == EN_VSCROLL_RAW {
                    editor_window::invalidate_gutter();
                }
                // 물리키 기반 입력으로 전환했으므로 EN_CHANGE 후처리는 수행하지 않는다.
                if notif == EN_CHANGE as u16 {
                    return LRESULT(0);
                }
            }

            match ctrl_id as u32 {
                editor_window::IDC_MODE_HAN => {
                    if notif == BN_CLICKED as u16 {
                        set_input_mode(InputMode::Han);
                        focus_editor();
                    }
                }
                editor_window::IDC_MODE_ENG => {
                    if notif == BN_CLICKED as u16 {
                        set_input_mode(InputMode::Eng);
                        focus_editor();
                    }
                }
                editor_window::IDC_ALWAYS_ON_TOP_CHECK => {
                    if notif == BN_CLICKED as u16 {
                        toggle_always_on_top(hwnd);
                        focus_editor();
                    }
                }
                editor_window::IDC_OPACITY_BUTTON => {
                    if notif == BN_CLICKED as u16 {
                        toggle_opacity_slider(hwnd);
                    }
                }
                editor_window::IDC_WORD_WRAP_CHECK => {
                    if notif == BN_CLICKED as u16 {
                        toggle_word_wrap(hwnd);
                    }
                }
                editor_window::IDC_SHOW_TABS => {
                    if notif == BN_CLICKED as u16 {
                        toggle_whitespace_mark(false);
                    }
                }
                editor_window::IDC_SHOW_NEWLINES => {
                    if notif == BN_CLICKED as u16 {
                        toggle_whitespace_mark(true);
                    }
                }
                editor_window::IDC_LENS => {
                    toggle_lens(hwnd);
                    if !window_opacity::is_open() {
                        focus_editor();
                    }
                }
                editor_window::IDC_CLOSE => {
                    SendMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                editor_window::IDC_DRAW_MODE => toggle_drawing_mode(),
                editor_window::IDC_PEN => set_tool(canvas_window::Tool::Pen),
                editor_window::IDC_ERASER => set_tool(canvas_window::Tool::Eraser),
                editor_window::IDC_HAND_TOOL => set_tool(canvas_window::Tool::Hand),
                editor_window::IDC_PEN_STYLE => {
                    if let Some(cfg) = G_CONFIG.as_ref() {
                        pen_popup::toggle(
                            hwnd,
                            editor_window::pen_style_button_screen_rect(),
                            pen_color(cfg),
                            cfg.pen_width,
                            on_pen_change,
                        );
                    }
                }
                editor_window::IDC_COPY_IMAGE => {
                    if let Some(drawing) = canvas_window::drawing() {
                        canvas_export::copy_to_clipboard(hwnd, drawing);
                    }
                }
                editor_window::IDC_SAVE_IMAGE => {
                    if let Some(drawing) = canvas_window::drawing() {
                        canvas_export::save_as_png(hwnd, drawing);
                    }
                }
                editor_window::IDC_GUTTER_LINE => {
                    // 행 번호 클릭: 조합을 확정한 뒤 그 논리 행 전체를 선택
                    commit_composition();
                    if let Some((start, end)) = editor_window::gutter_click_selection() {
                        set_selection(G_HWND_EDIT, start, end);
                    }
                    focus_editor();
                    editor_window::invalidate_gutter();
                }
                IDM_TOGGLE_WINDOW => {
                    if IsWindowVisible(hwnd).as_bool() {
                        hide_window(hwnd);
                    } else {
                        show_window(hwnd);
                    }
                }
                IDM_ALWAYS_ON_TOP => toggle_always_on_top(hwnd),
                IDM_WORD_WRAP => toggle_word_wrap(hwnd),
                IDM_START_WITH_WINDOWS => toggle_start_with_windows(),
                IDM_GLOBAL_HOTKEY => toggle_global_hotkey(hwnd),
                IDM_VOLUME_KEYS => toggle_volume_keys(hwnd),
                IDM_THEME_SYSTEM => set_theme_mode(hwnd, ThemeMode::System),
                IDM_THEME_LIGHT => set_theme_mode(hwnd, ThemeMode::Light),
                IDM_THEME_DARK => set_theme_mode(hwnd, ThemeMode::Dark),
                IDM_ABOUT => tray_manager::open_homepage(),
                IDM_EXIT => {
                    // 정리는 WM_DESTROY 한 곳에서 한다
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }

        WM_TRAY => {
            // NOTIFYICON_VERSION_4: LOWORD(lparam)=이벤트, wparam=기준 좌표
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                NIN_SELECT | NIN_KEYSELECT => tray_toggle_window(hwnd),
                WM_LBUTTONDBLCLK => show_window(hwnd),
                WM_CONTEXTMENU => {
                    let anchor = POINT {
                        x: (wparam.0 & 0xFFFF) as i16 as i32,
                        y: ((wparam.0 >> 16) & 0xFFFF) as i16 as i32,
                    };
                    let visible = IsWindowVisible(hwnd).as_bool();
                    if let Some(cfg) = G_CONFIG.as_ref() {
                        tray_manager::show_context_menu(hwnd, cfg, visible, anchor);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }

        WM_CLOSE => {
            // 닫기 버튼은 종료 대신 숨김 처리하되 마지막 창 위치/크기는 저장
            hide_window(hwnd);
            LRESULT(0)
        }

        WM_SYSCOMMAND => {
            let cmd = (wparam.0 & 0xFFF0) as u32;
            if cmd == SC_MINIMIZE {
                // 최소화 명령 가로채기: 닫기 버튼과 동일하게 트레이로 숨김 처리
                hide_window(hwnd);
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }

        WM_SETTINGCHANGE => {
            // Windows 라이트/다크 테마 변경
            if system_theme::is_theme_change(lparam) {
                apply_theme(hwnd);
            }
            LRESULT(0)
        }

        WM_DWMCOLORIZATIONCOLORCHANGED_RAW => {
            // 강조색 변경
            apply_theme(hwnd);
            LRESULT(0)
        }

        WM_DESTROY => {
            save_window_bounds(hwnd);
            volume_keys::disable();
            cleanup_embedded_font();
            canvas_window::cleanup();
            lens_window::disable();
            editor_window::cleanup();
            if let Some(nid) = &G_NOTIFY_ICON_DATA {
                tray_manager::remove_tray_icon(nid);
            }
            let (small, big) = std::mem::take(&mut G_WINDOW_ICONS);
            for icon in [small, big] {
                if icon != HICON(0 as _) {
                    let _ = DestroyIcon(icon);
                }
            }
            PostQuitMessage(0);
            LRESULT(0)
        }

        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // 탭·개행 표시 중에는 본문과 기호를 메모리 DC에서 합쳐 그린다 (깜빡임 방지)
    if editor_window::whitespace_marks_enabled() {
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                editor_window::paint_edit_with_marks(hwnd, G_ORIG_EDIT_PROC);
                return LRESULT(0);
            }
            _ => {}
        }
    }
    let result = edit_proc_inner(hwnd, msg, wparam, lparam);
    // 커서 이동·스크롤·편집 후 행 번호 거터 갱신
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR | WM_MOUSEWHEEL | WM_VSCROLL | WM_HSCROLL
        | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_PASTE | WM_CUT | WM_SETFOCUS | WM_SIZE => {
            editor_window::invalidate_gutter();
        }
        _ => {}
    }
    if editor_window::whitespace_marks_enabled() && redraws_text(msg, wparam) {
        // 배경을 지우지 않고 다시 그리기만 요청한다. 여러 번 요청돼도 WM_PAINT 한 번으로 합쳐진다.
        let _ = InvalidateRect(hwnd, None, false);
    }
    result
}

/// EDIT가 WM_PAINT 밖에서 글자를 직접 그렸을 수 있는 메시지인지 (입력·선택·스크롤).
/// 그런 메시지 뒤에는 기호가 빠진 자리가 생기므로 다시 그리기를 요청한다.
fn redraws_text(msg: u32, wparam: WPARAM) -> bool {
    const MK_LBUTTON: usize = 0x0001;
    const EM_SETSEL_MSG: u32 = 0x00B1;
    const EM_REPLACESEL_MSG: u32 = 0x00C2;
    const EM_UNDO_MSG: u32 = 0x00C7;
    match msg {
        WM_MOUSEMOVE => wparam.0 & MK_LBUTTON != 0,
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR | WM_LBUTTONDOWN | WM_LBUTTONUP
        | WM_LBUTTONDBLCLK | WM_TIMER | WM_MOUSEWHEEL | WM_VSCROLL | WM_HSCROLL | WM_SETFOCUS
        | WM_KILLFOCUS | WM_PASTE | WM_CUT | WM_CLEAR | WM_UNDO | WM_SETTEXT | EM_SETSEL_MSG
        | EM_REPLACESEL_MSG | EM_UNDO_MSG => true,
        _ => false,
    }
}

/// 클립보드에서 붙여넣을 글. 텍스트가 없고 탐색기에서 복사한 파일이 있으면 큰따옴표로 감싼 전체 경로를 한 줄에 하나씩 돌려준다.
/// 둘 다 없거나 클립보드를 열 수 없으면 None.
unsafe fn clipboard_text(owner: HWND) -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    const CF_HDROP: u32 = 15;
    OpenClipboard(owner).ok()?;
    let mut text = None;
    if let Ok(handle) = GetClipboardData(CF_UNICODETEXT) {
        let hglobal = HGLOBAL(handle.0);
        let ptr = GlobalLock(hglobal) as *const u16;
        if !ptr.is_null() {
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            text = Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)));
            let _ = GlobalUnlock(hglobal);
        }
    } else if let Ok(handle) = GetClipboardData(CF_HDROP) {
        text = file_paths_text(HDROP(handle.0));
    }
    let _ = CloseClipboard();
    text
}

/// 파일 목록의 전체 경로를 탐색기의 "경로로 복사"(Ctrl+Shift+C)와 같은 꼴로 만든 글:
/// 경로마다 큰따옴표로 감싸고 줄바꿈으로 잇는다. 목록이 비었으면 None.
unsafe fn file_paths_text(files: HDROP) -> Option<String> {
    let count = DragQueryFileW(files, u32::MAX, None);
    let paths: Vec<String> = (0..count)
        .map(|i| {
            let len = DragQueryFileW(files, i, None) as usize;
            // 끝의 NUL까지 담을 자리
            let mut path = vec![0u16; len + 1];
            let copied = DragQueryFileW(files, i, Some(&mut path)) as usize;
            format!("\"{}\"", String::from_utf16_lossy(&path[..copied]))
        })
        .collect();
    (!paths.is_empty()).then(|| paths.join("\r\n"))
}

// 메시지가 만들어질 당시의 키 상태 (GetAsyncKeyState는 처리 시점 상태라 빠른 입력에서 어긋난다)
unsafe fn key_down(vk: VIRTUAL_KEY) -> bool {
    (GetKeyState(vk.0 as i32) as u16 & 0x8000) != 0
}

unsafe fn edit_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_CHAR || msg == WM_SYSCHAR {
        if !input().filter_char(wparam.0 as u32) {
            return LRESULT(0);
        }
        // WM_SYSCHAR(Alt+문자)는 EDIT가 글자를 넣지 않는다
        if msg == WM_CHAR {
            input().before_char(&editor_window::EditBuffer(hwnd), wparam.0 as u32);
        }
    }

    // 우클릭 메뉴의 실행 취소도 여러 단계 되돌리기로 (EDIT 기본은 한 단계뿐)
    const EM_UNDO_MSG: u32 = 0x00C7;
    if msg == WM_UNDO || msg == EM_UNDO_MSG {
        input().undo(&mut editor_window::EditBuffer(hwnd));
        return LRESULT(1);
    }
    // 잘라내기(Ctrl+X·Shift+Del·메뉴)와 메뉴의 삭제는 EDIT가 직접 처리하므로 그 전에 기록한다
    if msg == WM_CUT || msg == WM_CLEAR {
        input().before_edit_command(&editor_window::EditBuffer(hwnd));
    }

    if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
        let key = wparam.0 as u32;

        if msg == WM_SYSKEYDOWN && key == 'Z' as u32 {
            handle_alt_z_word_wrap(G_HWND_MAIN);
            return LRESULT(0);
        }

        let ev = KeyEvent {
            vk: key,
            shift: key_down(VK_SHIFT),
            ctrl: key_down(VK_CONTROL),
            alt: msg == WM_SYSKEYDOWN,
        };
        let mut buf = editor_window::EditBuffer(hwnd);
        if input().handle_key(&mut buf, ev) == KeyResult::Handled {
            return LRESULT(0);
        }
    }

    if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN {
        input().on_mouse_down();
    }

    // Ctrl+V·우클릭 붙여넣기 모두 WM_PASTE로 온다. LF·CR 개행을 CRLF로 맞춰 넣는다
    // (EDIT는 CRLF만 줄바꿈으로 보여 준다). 클립보드에 텍스트도 파일도 없으면 기본 동작에 맡긴다.
    if msg == WM_PASTE {
        if let Some(text) = clipboard_text(hwnd) {
            let mut buf = editor_window::EditBuffer(hwnd);
            input().paste(&mut buf, &text);
            return LRESULT(0);
        }
    }

    CallWindowProcW(G_ORIG_EDIT_PROC, hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 탐색기가 클립보드에 넣는 것과 같은 파일 목록(DROPFILES + NUL로 끝나는 경로들 + NUL)
    unsafe fn file_list(paths: &[&str]) -> HGLOBAL {
        use windows::Win32::System::Memory::{GlobalAlloc, GMEM_MOVEABLE};
        const HEADER_LEN: usize = 20;
        let mut chars: Vec<u16> = Vec::new();
        for path in paths {
            chars.extend(path.encode_utf16().chain([0]));
        }
        chars.push(0);
        let mut bytes = vec![0u8; HEADER_LEN];
        bytes[0] = HEADER_LEN as u8; // pFiles: 경로가 시작하는 위치
        bytes[16] = 1; // fWide: UTF-16 경로
        bytes.extend(chars.iter().flat_map(|c| c.to_le_bytes()));
        let hglobal = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
        let ptr = GlobalLock(hglobal) as *mut u8;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(hglobal);
        hglobal
    }

    #[test]
    fn test_copied_files_become_one_path_per_line() {
        let text_of = |paths: &[&str]| unsafe {
            let hglobal = file_list(paths);
            let text = file_paths_text(HDROP(hglobal.0));
            let _ = GlobalFree(hglobal);
            text
        };
        assert_eq!(text_of(&[r"D:\work\a.zip"]).as_deref(), Some(r#""D:\work\a.zip""#));
        assert_eq!(
            text_of(&[r"D:\한글 폴더\辞書.zip", r"D:\work\b"]).as_deref(),
            Some("\"D:\\한글 폴더\\辞書.zip\"\r\n\"D:\\work\\b\"")
        );
        assert_eq!(text_of(&[]), None);
    }

    #[test]
    fn test_composer_backspace_syllable_in_main_flow() {
        let mut composer = hangul_engine::HangulComposer::new();
        let mut committed = String::new();
        let mut composing = String::new();
        for ch in "gksrmf".chars() {
            let step = composer.feed_key(ch);
            committed.push_str(&step.committed);
            composing = step.composing;
        }
        assert_eq!(format!("{committed}{composing}"), "한글");
        assert_eq!(composer.pop_key(), "그");
    }
}
