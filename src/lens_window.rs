// 번역 렌즈 모듈
// 마우스가 멈춘 줄을 작업 스레드에서 읽고, 그 줄 바로 아래 창에 내용어 풀이를 한 줄씩 보여 준다.
// 언어는 줄마다 정한다. 한자가 든 일본어 낱말에는 읽는 법도 붙인다

use std::sync::mpsc::{channel, Receiver, Sender};

use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{
            Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
            LibraryLoader::GetModuleHandleW,
            SystemInformation::GetTickCount,
            Threading::GetCurrentThreadId,
        },
        UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON},
        UI::WindowsAndMessaging::*,
    },
};

use crate::editor_window::{self, px};
use crate::screen_ocr::{self, Line, Screen, Script, SCALE};
use crate::{en_ko, ja_ko};

const LENS_CLASS: PCWSTR = w!("k2g_lens");
const WM_LENS_RESULT: u32 = WM_APP + 20;
const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 50;
// 마우스가 이만큼 멈춰 있으면 읽는다 (ms)
const HOVER_MS: u32 = 300;
// 이 안의 움직임은 멈춘 것으로 본다 (px)
const HOVER_SLACK: u32 = 3;
// 마우스 위아래로 읽을 높이 (96 DPI 기준). 제목처럼 큰 글자도 들어가야 한다
const BAND: i32 = 64;
const PAD: i32 = 4;
// 원문 줄과 풀이 창 사이 (96 DPI 기준)
const LINE_GAP: i32 = 4;

/// 작업 스레드에 맡기는 일. HWND는 스레드를 넘길 수 없어 정수로 보낸다.
struct Request {
    id: usize,
    area: RECT,
    point: POINT,
    /// 캡처에서 뺄 이 앱의 창
    windows: Vec<isize>,
    reply_to: isize,
}

/// 풀이 한 줄: 기본형 원문, 읽는 법(한자가 든 일본어 낱말만), 뜻
struct Row {
    word: String,
    reading: Option<String>,
    meaning: String,
}

struct Translation {
    /// 원문이 있는 자리 (화면 좌표)
    line: RECT,
    rows: Vec<Row>,
}

/// 결과 창 안의 한 줄. 빈 글은 그리지 않는다
struct ShownRow {
    word: Vec<u16>,
    reading: Vec<u16>,
    meaning: Vec<u16>,
    word_rect: RECT,
    reading_rect: RECT,
    meaning_rect: RECT,
}

/// 결과 창 안의 배치
struct Shown {
    line: RECT,
    rows: Vec<ShownRow>,
    word_font: HFONT,
    reading_font: HFONT,
    meaning_font: HFONT,
}

impl Drop for Shown {
    fn drop(&mut self) {
        unsafe {
            for font in [self.word_font, self.reading_font, self.meaning_font] {
                let _ = DeleteObject(HGDIOBJ(font.0));
            }
        }
    }
}

struct Lens {
    hwnd: HWND,
    owner: HWND,
    worker: Sender<Request>,
    /// 마지막 요청 번호. 이보다 오래된 결과는 버린다
    last_id: usize,
    point: POINT,
    still_since: u32,
    asked: bool,
    shown: Option<Shown>,
}

// 단일 인스턴스 앱이므로 모듈 전역으로 관리. 켜져 있을 때만 Some
static mut G_LENS: Option<Lens> = None;

// ---------- 작업 스레드 ----------

fn run_worker(requests: Receiver<Request>) {
    unsafe {
        // 읽는 법을 알려 주는 JapanesePhoneticAnalyzer는 STA에서만 쓸 수 있다
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    while let Ok(mut request) = requests.recv() {
        // 밀린 요청은 건너뛰고 마지막 것만 처리한다
        while let Ok(newer) = requests.try_recv() {
            request = newer;
        }
        let Some(result) = translate_at(&request) else { continue };
        let result = Box::into_raw(Box::new(result));
        unsafe {
            let hwnd = HWND(request.reply_to as _);
            if PostMessageW(hwnd, WM_LENS_RESULT, WPARAM(request.id), LPARAM(result as isize)).is_err() {
                drop(Box::from_raw(result));
            }
        }
    }
}

fn translate_at(request: &Request) -> Option<Translation> {
    let windows: Vec<HWND> = request.windows.iter().map(|&h| HWND(h as _)).collect();
    let screen = unsafe { Screen::capture(request.area, &windows) }?;
    let read = |script, scale| screen_ocr::line_at(&screen.read(script, scale)?, request.point.x, request.point.y);
    // 일본어 인식은 영어도 읽으므로 먼저 쓴다
    let line = read(Script::Japanese, SCALE).or_else(|| read(Script::English, SCALE))?;
    if en_ko::is_english(&line.text) {
        let (text, rect) = match read(Script::English, SCALE) {
            Some(line) => (en_ko::normalize(&line.spaced), line.rect),
            None => read_english_twice(&line, |scale| read(Script::Japanese, scale)),
        };
        if let Some(glosses) = en_ko::glosses(&text) {
            let rows = glosses.into_iter().map(|g| Row { word: g.word, reading: None, meaning: g.meaning }).collect();
            return Some(Translation { line: rect, rows });
        }
    }
    let text = ja_ko::normalize(&line.text);
    let rows = ja_ko::glosses(&text)?
        .into_iter()
        .map(|g| {
            // 읽는 법을 못 얻으면 원문 그대로 돌아온다
            let reading = g.word.chars().any(screen_ocr::is_kanji).then(|| screen_ocr::furigana(&g.word));
            let reading = reading.filter(|r| !r.chars().any(screen_ocr::is_kanji));
            Row { word: g.word, reading, meaning: g.meaning }
        })
        .collect::<Vec<_>>();
    (!rows.is_empty()).then_some(Translation { line: line.rect, rows })
}

/// 일본어 인식으로 영어를 읽으면 작은 글자를 자주 틀리는데, 확대 배율마다 틀리는 곳이 다르다.
/// 같은 결과가 두 번 나올 때까지 배율을 바꿔 읽고, 그래도 다르면 가장 영어다운 것을 쓴다.
fn read_english_twice(first: &Line, read: impl Fn(i32) -> Option<Line>) -> (String, RECT) {
    let mut seen = vec![(en_ko::normalize(&first.spaced), first.rect)];
    for scale in [SCALE + 1, SCALE + 2, SCALE - 1] {
        let Some(line) = read(scale) else { continue };
        let text = en_ko::normalize(&line.spaced);
        if seen.iter().any(|(t, _)| t.eq_ignore_ascii_case(&text)) {
            return (text, line.rect);
        }
        seen.push((text, line.rect));
    }
    seen.into_iter().max_by_key(|(text, _)| en_ko::legibility(text)).unwrap_or_default()
}

// ---------- 켜고 끄기 ----------

pub unsafe fn is_enabled() -> bool {
    G_LENS.is_some()
}

/// 번역 렌즈를 켠다. 이미 켜져 있거나 창을 만들지 못하면 아무 일도 하지 않는다.
pub unsafe fn enable(owner: HWND) {
    if G_LENS.is_some() {
        return;
    }
    let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(lens_wnd_proc),
        hInstance: hinstance,
        lpszClassName: LENS_CLASS,
        ..Default::default()
    };
    RegisterClassW(&class);
    // 마우스를 통과시켜(LAYERED|TRANSPARENT) 덮인 채로도 에디터를 쓸 수 있다
    let Ok(hwnd) = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        LENS_CLASS,
        None,
        WS_POPUP,
        0,
        0,
        1,
        1,
        owner,
        None,
        hinstance,
        None,
    ) else {
        return;
    };
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);

    // 끄면 Sender가 사라져 스레드도 끝난다
    let (worker, requests) = channel();
    std::thread::spawn(move || run_worker(requests));
    G_LENS = Some(Lens {
        hwnd,
        owner,
        worker,
        last_id: 0,
        point: POINT { x: i32::MIN, y: i32::MIN },
        still_since: 0,
        asked: false,
        shown: None,
    });
    SetTimer(hwnd, TIMER_ID, TIMER_MS, None);
}

pub unsafe fn disable() {
    if let Some(lens) = G_LENS.take() {
        let _ = DestroyWindow(lens.hwnd);
    }
}

/// 보여 주던 풀이를 치운다. 창이 움직이거나 테마·DPI가 바뀌면 호출한다.
pub unsafe fn reset() {
    if let Some(lens) = G_LENS.as_mut() {
        lens.clear();
        lens.still_since = GetTickCount();
        lens.asked = false;
    }
}

// ---------- 마우스 멈춤 ----------

fn contains(r: &RECT, p: POINT, slack: i32) -> bool {
    p.x >= r.left - slack && p.x < r.right + slack && p.y >= r.top - slack && p.y < r.bottom + slack
}

unsafe extern "system" fn collect_window(hwnd: HWND, list: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd).as_bool() {
        (*(list.0 as *mut Vec<isize>)).push(hwnd.0 as isize);
    }
    TRUE
}

impl Lens {
    /// 풀이를 숨기고 아직 오지 않은 결과도 버린다.
    unsafe fn clear(&mut self) {
        self.last_id += 1;
        if self.shown.take().is_some() {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// 상단바를 뺀 메인 창 안쪽 (화면 좌표)
    unsafe fn view_rect(&self) -> RECT {
        let mut client = RECT::default();
        let _ = GetClientRect(self.owner, &mut client);
        let mut origin = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(self.owner, &mut origin);
        RECT {
            left: origin.x,
            top: origin.y + editor_window::toolbar_height(),
            right: origin.x + client.right,
            bottom: origin.y + client.bottom,
        }
    }

    unsafe fn tick(&mut self) {
        let mut point = POINT::default();
        if GetCursorPos(&mut point).is_err() {
            return;
        }
        let view = self.view_rect();
        let over = IsWindowVisible(self.owner).as_bool()
            && contains(&view, point, 0)
            && GetAncestor(WindowFromPoint(point), GA_ROOT) == self.owner;
        let now = GetTickCount();

        if let Some(shown) = self.shown.as_ref() {
            if over && contains(&shown.line, point, px(2)) {
                self.point = point;
                return;
            }
            self.clear();
        }
        let moved = point.x.abs_diff(self.point.x).max(point.y.abs_diff(self.point.y));
        let pressed = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
            .iter()
            .any(|k| GetAsyncKeyState(k.0 as i32) as u16 & 0x8000 != 0);
        if !over || pressed || moved > HOVER_SLACK {
            if self.asked {
                self.clear();
            }
            self.point = point;
            self.still_since = now;
            self.asked = false;
            return;
        }
        if !self.asked && now.wrapping_sub(self.still_since) >= HOVER_MS {
            self.asked = true;
            self.ask(view, point);
        }
    }

    unsafe fn ask(&mut self, view: RECT, point: POINT) {
        let band = px(BAND);
        let area = RECT {
            top: (point.y - band).max(view.top),
            bottom: (point.y + band).min(view.bottom),
            ..view
        };
        let mut windows: Vec<isize> = Vec::new();
        let list = LPARAM(&mut windows as *mut Vec<isize> as isize);
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(collect_window), list);
        self.last_id += 1;
        let reply_to = self.hwnd.0 as isize;
        let _ = self.worker.send(Request { id: self.last_id, area, point, windows, reply_to });
    }

    /// 원문 줄 바로 아래(공간이 모자라면 위)에 보여 준다. 원문과 풀이를 함께 볼 수 있도록 줄은 가리지 않는다.
    unsafe fn show(&mut self, t: Translation) {
        let line = t.line;
        let line_h = line.bottom - line.top;
        let size = (line_h * 9 / 10).clamp(px(14), px(28));
        let word_font = font(size, w!("Yu Gothic UI"));
        let reading_font = font((size * 7 / 10).max(px(11)), w!("Yu Gothic UI"));
        let meaning_font = font(size, w!("Pretendard"));
        let pad = px(PAD);
        let (gap, column_gap, row_gap) = (px(4), px(14), px(2));

        let hdc = GetDC(self.hwnd);
        let measured: Vec<_> = t
            .rows
            .into_iter()
            .map(|row| {
                let word: Vec<u16> = row.word.encode_utf16().collect();
                let reading: Vec<u16> = row.reading.map_or(String::new(), |r| format!("({r})")).encode_utf16().collect();
                let meaning: Vec<u16> = row.meaning.encode_utf16().collect();
                let sizes = [measure(hdc, word_font, &word), measure(hdc, reading_font, &reading), measure(hdc, meaning_font, &meaning)];
                (word, reading, meaning, sizes)
            })
            .collect();
        ReleaseDC(self.hwnd, hdc);

        // 원문 열 너비는 가장 긴 원문(+읽는 법)에 맞춘다
        let head_w = |s: &[(i32, i32); 3]| s[0].0 + if s[1].0 > 0 { gap + s[1].0 } else { 0 };
        let column = measured.iter().map(|(_, _, _, s)| head_w(s)).max().unwrap_or(0);
        let meaning_x = pad + column + column_gap;
        let mut rows = Vec::new();
        let (mut y, mut w) = (pad, 0);
        for (word, reading, meaning, s) in measured {
            let h = s.iter().map(|&(_, h)| h).max().unwrap_or(0);
            let at = |x: i32, (cw, ch): (i32, i32)| RECT { left: x, top: y + (h - ch) / 2, right: x + cw, bottom: y + (h - ch) / 2 + ch };
            rows.push(ShownRow {
                word_rect: at(pad, s[0]),
                reading_rect: at(pad + s[0].0 + gap, s[1]),
                meaning_rect: at(meaning_x, s[2]),
                word,
                reading,
                meaning,
            });
            w = w.max(meaning_x + s[2].0 + pad);
            y += h + row_gap;
        }
        let (w, h) = (w, y - row_gap + pad);

        let gap = px(LINE_GAP);
        let (mut x, mut y) = (line.left - pad, line.bottom + gap);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(MonitorFromRect(&line, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            let work = mi.rcWork;
            x = x.min(work.right - w).max(work.left);
            // 아래가 모자라면 줄 위로 올린다. 위도 모자라면 화면 안에서 아래쪽에 맞춘다
            if y + h > work.bottom {
                let above = line.top - gap - h;
                y = if above >= work.top { above } else { (work.bottom - h).max(work.top) };
            }
        }
        self.shown = Some(Shown { line, rows, word_font, reading_font, meaning_font });
        let _ = SetWindowPos(self.hwnd, HWND_TOP, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER);
        let _ = InvalidateRect(self.hwnd, None, false);
    }
}

// ---------- 그리기 ----------

const TEXT_FORMAT: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_LEFT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0);

unsafe fn font(height: i32, face: PCWSTR) -> HFONT {
    CreateFontW(
        -height,
        0,
        0,
        0,
        FW_NORMAL.0 as i32,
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

/// 한 줄로 쓸 때의 너비와 높이
unsafe fn measure(hdc: HDC, font: HFONT, text: &[u16]) -> (i32, i32) {
    // 빈 슬라이스의 주소는 가짜라서 DrawTextW에 넘기면 앱이 죽는다
    if text.is_empty() {
        return (0, 0);
    }
    let old = SelectObject(hdc, HGDIOBJ(font.0));
    let mut text = text.to_vec();
    let mut r = RECT::default();
    DrawTextW(hdc, &mut text, &mut r, TEXT_FORMAT | DT_CALCRECT);
    SelectObject(hdc, old);
    (r.right, r.bottom)
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let theme = editor_window::theme();
    FillRect(hdc, &client, editor_window::editor_bg_brush());
    let border = CreateSolidBrush(theme.badge_border);
    FrameRect(hdc, &client, border);
    let _ = DeleteObject(HGDIOBJ(border.0));
    if let Some(shown) = G_LENS.as_mut().and_then(|l| l.shown.as_mut()) {
        let _ = SetBkMode(hdc, TRANSPARENT);
        let old = SelectObject(hdc, HGDIOBJ(shown.word_font.0));
        let fonts = [(shown.word_font, theme.text), (shown.reading_font, theme.accent), (shown.meaning_font, theme.text)];
        for row in &mut shown.rows {
            let cells = [(&mut row.word, row.word_rect), (&mut row.reading, row.reading_rect), (&mut row.meaning, row.meaning_rect)];
            for ((text, rect), (font, color)) in cells.into_iter().zip(fonts) {
                // 빈 슬라이스의 주소는 가짜라서 DrawTextW에 넘기면 앱이 죽는다
                if text.is_empty() {
                    continue;
                }
                SelectObject(hdc, HGDIOBJ(font.0));
                let _ = SetTextColor(hdc, color);
                DrawTextW(hdc, text, &mut rect.clone(), TEXT_FORMAT);
            }
        }
        SelectObject(hdc, old);
    }
    let _ = EndPaint(hwnd, &ps);
}

unsafe extern "system" fn lens_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER => {
            if let Some(lens) = G_LENS.as_mut() {
                lens.tick();
            }
            LRESULT(0)
        }
        WM_LENS_RESULT => {
            let result = Box::from_raw(lparam.0 as *mut Translation);
            if let Some(lens) = G_LENS.as_mut().filter(|l| l.last_id == wparam.0) {
                lens.show(*result);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
