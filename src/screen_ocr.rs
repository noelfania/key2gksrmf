// 화면 글자 인식 모듈
// 앱 뒤의 화면 캡처, Windows 내장 OCR(일본어·영어), 마우스가 놓인 줄 고르기, 후리가나
//
// 모두 PC 안에서 처리하며 인터넷을 쓰지 않는다. 시간이 걸리므로 작업 스레드에서 호출한다.

use windows::{
    core::*,
    Globalization::{JapanesePhoneticAnalyzer, Language},
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::DwmFlush,
            Gdi::*,
            GdiPlus::{
                GdipCreateBitmapFromScan0, GdipDeleteGraphics, GdipDisposeImage, GdipDrawImageRectI,
                GdipFlush, GdipGetImageGraphicsContext, GdipSetInterpolationMode,
                GdipSetPixelOffsetMode, FlushIntentionSync, GpBitmap, GpGraphics, GpImage,
                InterpolationModeHighQualityBicubic, PixelOffsetModeHighQuality, Status,
            },
        },
        UI::WindowsAndMessaging::*,
    },
};

const PIXEL_FORMAT_32BPP_RGB: i32 = 0x0002_2009;
// 작은 글씨가 잘 읽히도록 키우는 배율
pub const SCALE: i32 = 3;
// 한 번에 읽는 법을 물을 수 있는 글자 수 (JapanesePhoneticAnalyzer 제한은 100자)
const PHONETIC_CHUNK: usize = 90;

/// 인식된 글자 조각과 화면 좌표
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub rect: RECT,
}

/// 마우스가 놓인 줄
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// 일본어로 볼 때의 글. 글자마다 나뉜 일본어를 붙여 쓴다
    pub text: String,
    /// 영어로 볼 때의 글. 원문에서 벌어진 곳을 모두 띄어 쓴다
    pub spaced: String,
    pub rect: RECT,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Japanese,
    English,
}

// ---------- 캡처 ----------

/// 살아 있는 동안 창들을 화면 캡처에서 뺀다. 계속 걸어 두면 사용자가 찍는 스크린샷에서도
/// 앱이 사라지므로 캡처하는 순간에만 쓴다.
struct HiddenFromCapture<'a>(&'a [HWND]);

impl<'a> HiddenFromCapture<'a> {
    unsafe fn new(windows: &'a [HWND]) -> Option<Self> {
        let guard = HiddenFromCapture(windows);
        for &hwnd in windows {
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).ok()?;
        }
        // 다음 화면 합성부터 적용된다
        let _ = DwmFlush();
        let _ = DwmFlush();
        Some(guard)
    }
}

impl Drop for HiddenFromCapture<'_> {
    fn drop(&mut self) {
        for &hwnd in self.0 {
            unsafe {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_NONE);
            }
        }
    }
}

/// 위에서 아래로 저장된 32bpp BGRX 픽셀
struct Pixels {
    w: i32,
    h: i32,
    data: Vec<u8>,
}

/// `windows`를 뺀 화면의 `area`를 찍는다.
unsafe fn capture(area: RECT, windows: &[HWND]) -> Option<Pixels> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    let screen = GetDC(None);
    let hdc = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, w, h);
    let old = SelectObject(hdc, HGDIOBJ(bmp.0));
    let copied = match HiddenFromCapture::new(windows) {
        Some(_guard) => BitBlt(hdc, 0, 0, w, h, screen, area.left, area.top, SRCCOPY).is_ok(),
        None => false,
    };
    SelectObject(hdc, old);

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut data = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(hdc, bmp, 0, h as u32, Some(data.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
    let _ = DeleteObject(HGDIOBJ(bmp.0));
    let _ = DeleteDC(hdc);
    ReleaseDC(None, screen);
    (copied && lines == h).then_some(Pixels { w, h, data })
}

/// 흑백으로 바꾸고 명암을 끝까지 벌린다. 옅은 회색 글자의 인식률이 크게 오른다.
fn stretch_contrast(p: &mut Pixels) {
    let gray = |c: &[u8]| ((c[0] as u32 * 29 + c[1] as u32 * 150 + c[2] as u32 * 77) >> 8) as usize;
    let mut count = [0usize; 256];
    for c in p.data.chunks_exact(4) {
        count[gray(c)] += 1;
    }
    // 양 끝 0.5%는 잡티로 보고 버린다
    let cut = p.data.len() / 4 / 200;
    let edge = |levels: &mut dyn Iterator<Item = usize>| {
        let mut seen = 0;
        for i in levels {
            seen += count[i];
            if seen > cut {
                return i;
            }
        }
        0
    };
    let (low, high) = (edge(&mut (0..256)), edge(&mut (0..256).rev()));
    for c in p.data.chunks_exact_mut(4) {
        let v = (gray(c).clamp(low, high.max(low)) - low) * 255 / (high.max(low + 1) - low);
        c[..3].fill(v as u8);
    }
}

unsafe fn enlarge(src: &Pixels, scale: i32) -> Option<Pixels> {
    let (w, h) = (src.w * scale, src.h * scale);
    let mut out = Pixels { w, h, data: vec![0u8; (w * h * 4) as usize] };
    let mut from: *mut GpBitmap = std::ptr::null_mut();
    let mut to: *mut GpBitmap = std::ptr::null_mut();
    let mut g: *mut GpGraphics = std::ptr::null_mut();
    let bitmap = |p: &Pixels, data: *const u8, image: *mut *mut GpBitmap| {
        GdipCreateBitmapFromScan0(p.w, p.h, p.w * 4, PIXEL_FORMAT_32BPP_RGB, Some(data), image) == Status(0)
    };
    let data = out.data.as_mut_ptr();
    let ready = bitmap(src, src.data.as_ptr(), &mut from)
        && bitmap(&out, data, &mut to)
        && GdipGetImageGraphicsContext(to as *mut GpImage, &mut g) == Status(0);
    let mut ok = false;
    if ready {
        GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
        ok = GdipDrawImageRectI(g, from as *mut GpImage, 0, 0, w, h) == Status(0);
        GdipFlush(g, FlushIntentionSync);
    }
    if !g.is_null() {
        GdipDeleteGraphics(g);
    }
    for image in [from, to] {
        if !image.is_null() {
            GdipDisposeImage(image as *mut GpImage);
        }
    }
    ok.then_some(out)
}

// ---------- 글자 인식 ----------

/// 이 PC에 설치된 글자 인식 언어. 영어는 지역(en-US, en-GB)까지 붙어 있어 앞부분만 본다.
fn installed(script: Script) -> Option<Language> {
    let wanted = match script {
        Script::Japanese => "ja",
        Script::English => "en",
    };
    for language in OcrEngine::AvailableRecognizerLanguages().ok()? {
        if language.LanguageTag().is_ok_and(|tag| tag.to_string_lossy().split('-').next() == Some(wanted)) {
            return Some(language);
        }
    }
    None
}

/// 이 PC에 일본어나 영어 글자 인식이 설치되어 있는지
pub fn is_available() -> bool {
    installed(Script::Japanese).or(installed(Script::English)).is_some()
}

/// 인식하기 좋게 다듬은 화면 조각
pub struct Screen {
    shot: Pixels,
    area: RECT,
}

impl Screen {
    /// 화면의 `area`를 찍는다. `windows`(이 앱의 창)는 없는 것처럼 본다.
    pub unsafe fn capture(area: RECT, windows: &[HWND]) -> Option<Screen> {
        let mut shot = capture(area, windows)?;
        stretch_contrast(&mut shot);
        Some(Screen { shot, area })
    }

    /// `scale`배로 키워 글자를 읽는다. 그 언어의 인식 기능이 없으면 None.
    pub fn read(&self, script: Script, scale: i32) -> Option<Vec<Word>> {
        let language = installed(script)?;
        let limit = OcrEngine::MaxImageDimension().unwrap_or(2600) as i32;
        let scale = scale.min(limit / self.shot.w.max(self.shot.h)).max(1);
        let image = unsafe { enlarge(&self.shot, scale) }?;
        let words = read_words(&image, &language).ok()?;
        let to_screen = |v: f32, origin: i32| origin + (v / scale as f32).round() as i32;
        let word = |(text, r): (String, windows::Foundation::Rect)| Word {
            text,
            rect: RECT {
                left: to_screen(r.X, self.area.left),
                top: to_screen(r.Y, self.area.top),
                right: to_screen(r.X + r.Width, self.area.left),
                bottom: to_screen(r.Y + r.Height, self.area.top),
            },
        };
        Some(words.into_iter().map(word).collect())
    }
}

fn read_words(image: &Pixels, language: &Language) -> Result<Vec<(String, windows::Foundation::Rect)>> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(&image.data)?;
    let bitmap = SoftwareBitmap::Create(BitmapPixelFormat::Bgra8, image.w, image.h)?;
    bitmap.CopyFromBuffer(&writer.DetachBuffer()?)?;
    let engine = OcrEngine::TryCreateFromLanguage(language)?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let mut words = Vec::new();
    for line in result.Lines()? {
        for word in line.Words()? {
            words.push((word.Text()?.to_string_lossy(), word.BoundingRect()?));
        }
    }
    Ok(words)
}

// ---------- 줄 고르기 ----------

fn height(r: &RECT) -> i32 {
    r.bottom - r.top
}

fn union(a: &RECT, b: &RECT) -> RECT {
    RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

/// 마우스(`x`, `y`)가 놓인 줄. 글자 사이가 크게 벌어진 곳(다른 단, 다른 버튼)에서 끊는다.
/// OCR이 한 줄을 여러 줄로 나누기도 해서, OCR의 줄 구분 대신 글자 위치로 다시 묶는다.
pub fn line_at(words: &[Word], x: i32, y: i32) -> Option<Line> {
    // ー·。처럼 납작한 글자에도 걸리도록 둘레를 조금 넓혀 본다
    let distance = |r: &RECT| {
        let dx = (r.left - x).max(x - r.right).max(0);
        let dy = (r.top - y).max(y - r.bottom).max(0);
        dx.max(dy)
    };
    let seed = words.iter().min_by_key(|w| distance(&w.rect))?;
    let neighbors = |line: &RECT| -> Vec<&Word> {
        let mut row: Vec<&Word> = words
            .iter()
            .filter(|w| {
                let overlap = line.bottom.min(w.rect.bottom) - line.top.max(w.rect.top);
                overlap * 2 > height(&w.rect).min(height(line))
                    && height(&w.rect) < height(line) * 2
            })
            .collect();
        row.sort_by_key(|w| w.rect.left);
        row
    };
    // 납작한 글자에서 시작해도 줄 높이를 알 수 있게 옆 글자의 높이로 기준을 잡는다
    let tall = words
        .iter()
        .filter(|w| {
            let gap = (w.rect.left - seed.rect.right).max(seed.rect.left - w.rect.right);
            let middle = (seed.rect.top + seed.rect.bottom) / 2;
            gap < height(&w.rect) && w.rect.top <= middle && middle <= w.rect.bottom
        })
        .max_by_key(|w| height(&w.rect))
        .unwrap_or(seed);
    let row = neighbors(&tall.rect);
    let start = row.iter().position(|w| std::ptr::eq(*w, tall))?;
    let line_height = height(&tall.rect);
    let connected = |a: &Word, b: &Word| b.rect.left - a.rect.right < line_height * 3 / 2;

    let mut first = start;
    while first > 0 && connected(row[first - 1], row[first]) {
        first -= 1;
    }
    let mut last = start;
    while last + 1 < row.len() && connected(row[last], row[last + 1]) {
        last += 1;
    }

    let mut line = Line { text: String::new(), spaced: String::new(), rect: row[first].rect };
    for word in &row[first..=last] {
        // OCR은 일본어를 글자마다 나누어 준다. 띄어쓰기는 영어·숫자 사이에만 남긴다
        let ascii = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
        if ascii(line.text.chars().last()) && ascii(word.text.chars().next()) {
            line.text.push(' ');
            line.spaced.push(' ');
        } else if (word.rect.left - line.rect.right) * 6 >= line_height {
            line.spaced.push(' ');
        }
        line.text.push_str(&word.text);
        line.spaced.push_str(&word.text);
        line.rect = union(&line.rect, &word.rect);
    }
    (distance(&line.rect) <= line_height / 3).then_some(line)
}

// ---------- 후리가나 ----------

pub fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '々' | '〆' | 'ヶ')
}

/// 가타카나는 히라가나로, 전각 영문·숫자는 반각으로
fn to_hiragana(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{3000}' => ' ',
            'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// 히라가나로 적은 읽는 법. STA로 초기화한 스레드에서만 한자를 읽을 수 있다.
/// 한자가 없는 부분은 원문 그대로 쓴다(가타카나는 히라가나로).
pub fn furigana(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for chunk in chars.chunks(PHONETIC_CHUNK) {
        let chunk: String = chunk.iter().collect();
        match phonetic(&chunk) {
            // 숫자는 전각으로 돌아온다
            Ok(reading) if !reading.is_empty() => out.push_str(&reading),
            _ => out.push_str(&to_hiragana(&chunk)),
        }
    }
    out
}

fn phonetic(text: &str) -> Result<String> {
    let mut out = String::new();
    for word in JapanesePhoneticAnalyzer::GetWords(&HSTRING::from(text))? {
        let shown = word.DisplayText()?.to_string_lossy();
        if shown.chars().any(is_kanji) {
            out.push_str(&to_hiragana(&word.YomiText()?.to_string_lossy()));
        } else {
            out.push_str(&to_hiragana(&shown));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, left: i32, top: i32, right: i32, bottom: i32) -> Word {
        Word { text: text.to_string(), rect: RECT { left, top, right, bottom } }
    }

    #[test]
    fn test_line_at_picks_only_the_line_under_the_mouse() {
        let words = [
            word("利", 10, 10, 30, 30),
            word("用", 32, 10, 52, 30),
            word("ー", 54, 19, 74, 22),
            word("次", 10, 50, 30, 70),
        ];
        let line = line_at(&words, 60, 20).unwrap();
        assert_eq!(line.text, "利用ー");
        assert_eq!(line.rect, RECT { left: 10, top: 10, right: 74, bottom: 30 });
        assert_eq!(line_at(&words, 15, 60).unwrap().text, "次");
        assert_eq!(line_at(&words, 15, 40), None);
        assert_eq!(line_at(&words, 300, 20), None);
        assert_eq!(line_at(&[], 0, 0), None);
    }

    #[test]
    fn test_line_at_splits_at_wide_gaps_and_keeps_latin_spaces() {
        let words = [
            word("Pro", 10, 10, 40, 30),
            word("Plan", 46, 10, 90, 30),
            word("の", 92, 10, 112, 30),
            word("保", 200, 10, 220, 30),
        ];
        assert_eq!(line_at(&words, 50, 20).unwrap().text, "Pro Planの");
        assert_eq!(line_at(&words, 210, 20).unwrap().text, "保");
    }

    #[test]
    fn test_line_at_keeps_gaps_for_english() {
        // "for"의 r을 「로 잘못 읽어도 다음 낱말과 붙지 않아야 한다
        let words = [
            word("fo", 10, 10, 28, 30),
            word("「", 29, 10, 34, 30),
            word("files", 41, 10, 80, 30),
            word(".", 81, 26, 84, 30),
        ];
        assert_eq!(line_at(&words, 20, 20).unwrap().spaced, "fo「 files.");
    }

    #[test]
    fn test_stretch_contrast_uses_the_full_range() {
        let mut p = Pixels { w: 2, h: 1, data: vec![100, 100, 100, 0, 150, 150, 150, 0] };
        stretch_contrast(&mut p);
        assert_eq!(p.data, [0, 0, 0, 0, 255, 255, 255, 0]);
        let mut flat = Pixels { w: 1, h: 1, data: vec![255, 255, 255, 0] };
        stretch_contrast(&mut flat);
        assert_eq!(flat.data, [0, 0, 0, 0]);
    }

    #[test]
    fn test_to_hiragana() {
        assert_eq!(to_hiragana("リセット"), "りせっと");
        assert_eq!(to_hiragana("ヴ・ABC"), "ゔ・ABC");
    }

    /// 화면의 한 곳을 읽어 본다: OCR_AREA="왼쪽 위 오른쪽 아래" cargo test read_area -- --ignored --nocapture
    #[test]
    #[ignore]
    fn read_area() {
        use windows::Win32::Graphics::GdiPlus::{GdiplusStartup, GdiplusStartupInput};
        use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        let area = std::env::var("OCR_AREA").expect("OCR_AREA");
        let v: Vec<i32> = area.split(' ').map(|n| n.parse().unwrap()).collect();
        let area = RECT { left: v[0], top: v[1], right: v[2], bottom: v[3] };
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut token = 0;
            let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
            GdiplusStartup(&mut token, &input, std::ptr::null_mut());
            let scale = std::env::var("OCR_SCALE").map_or(SCALE, |s| s.parse().unwrap());
            let words = Screen::capture(area, &[]).unwrap().read(Script::Japanese, scale).unwrap();
            let mut seen: Vec<Line> = Vec::new();
            for w in &words {
                let (x, y) = ((w.rect.left + w.rect.right) / 2, (w.rect.top + w.rect.bottom) / 2);
                seen.extend(line_at(&words, x, y).filter(|line| !seen.contains(line)));
            }
            for line in seen {
                let ko = crate::en_ko::translate(&crate::en_ko::normalize(&line.spaced));
                println!("{:?}\n    {:?}\n    {ko:?}", line.text, line.spaced);
            }
        }
    }

    /// 실제 화면·OCR이 필요해 직접 실행한다: cargo test live_ocr -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_ocr() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        use windows::Win32::Graphics::GdiPlus::{GdiplusStartup, GdiplusStartupInput};
        use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut token = 0;
            let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
            GdiplusStartup(&mut token, &input, std::ptr::null_mut());
            let window = |text: PCWSTR, ex: WINDOW_EX_STYLE| {
                CreateWindowExW(ex | WS_EX_TOPMOST | WS_EX_NOACTIVATE, w!("STATIC"), text, WS_POPUP | WS_VISIBLE, 200, 200, 600, 60, None, None, None, None).unwrap()
            };
            let pump = || {
                let mut msg = MSG::default();
                for _ in 0..20 {
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            };
            let font = CreateFontW(-28, 0, 0, 0, 400, 0, 0, 0, 128, 0, 0, 5, 0, w!("Yu Gothic UI"));
            let back = window(w!("利用上限のリセット"), WINDOW_EX_STYLE(0));
            SendMessageW(back, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            pump();
            let front = window(w!("XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX"), WS_EX_LAYERED);
            SendMessageW(front, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            SetLayeredWindowAttributes(front, COLORREF(0), 130, LWA_ALPHA).unwrap();
            pump();
            let area = RECT { left: 200, top: 200, right: 800, bottom: 260 };
            println!("available: {}", is_available());
            let covered = capture(area, &[]).unwrap();
            let clean = capture(area, &[front]).unwrap();
            println!("exclusion changes pixels: {}", covered.data != clean.data);
            let front_id = front.0 as isize;
            let (words, reading, ms) = std::thread::spawn(move || {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let t = std::time::Instant::now();
                let words = Screen::capture(area, &[HWND(front_id as _)]).unwrap().read(Script::Japanese, SCALE).unwrap();
                let ms = t.elapsed().as_millis();
                (words, furigana("利用上限のリセット。過去30日間の利用状況を確認できます"), ms)
            })
            .join()
            .unwrap();
            assert_eq!(reading, "りようじょうげんのりせっと。かこ30にちかんのりようじょうきょうをかくにんできます");
            println!("{ms} ms {words:?}\n{reading}");
            let mut affinity = 0;
            GetWindowDisplayAffinity(front, &mut affinity).unwrap();
            assert_eq!(affinity, 0);
            let text: String = words.iter().map(|w| w.text.as_str()).collect();
            assert_eq!(text, "利用上限のリセット");
        }
    }
}
