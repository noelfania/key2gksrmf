// 그림 내보내기 모듈
// 그린 영역 전체를 흰 배경 이미지로 만들어 클립보드(CF_DIB)에 넣거나 PNG로 저장한다

use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Gdi::{BITMAPINFOHEADER, BI_RGB},
            GdiPlus::{
                FlushIntentionSync, GdipCreateBitmapFromScan0, GdipDeleteGraphics,
                GdipDisposeImage, GdipFlush, GdipGetImageGraphicsContext, GdipGraphicsClear,
                GdipSaveImageToFile, GdipSetSmoothingMode, GpBitmap, GpGraphics, GpImage,
                SmoothingModeAntiAlias, Status,
            },
        },
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            SystemInformation::GetLocalTime,
        },
        UI::{
            Controls::Dialogs::{
                GetSaveFileNameW, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
                OFN_PATHMUSTEXIST, OPENFILENAMEW,
            },
            WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK},
        },
    },
};

use crate::canvas_window::draw_stroke;
use crate::drawing::{Drawing, Pt};
use crate::{app_info, editor_window};

const CF_DIB: u32 = 8;
const PIXEL_FORMAT_24BPP_RGB: i32 = 0x0002_1808;
const PNG_ENCODER: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
const HEADER_SIZE: usize = std::mem::size_of::<BITMAPINFOHEADER>();
const MARGIN: i32 = 16;
// 이미지 한 장의 최대 크기. 캔버스가 무한이라 멀리 떨어진 두 점만으로도 거대해질 수 있다.
const MAX_SIDE: i64 = 30_000;
const MAX_PIXELS: i64 = 100_000_000;

/// 흰 배경에 그린 24bpp 이미지. `dib`는 BITMAPINFOHEADER + 아래에서 위로 쌓은 픽셀로, CF_DIB 형식 그대로다.
struct Picture {
    image: *mut GpBitmap,
    // image가 이 버퍼를 가리키므로 함께 살아 있어야 한다
    dib: Vec<u8>,
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.image as *mut GpImage);
        }
    }
}

/// 내보낼 이미지 크기. 비었거나 너무 크면 None.
fn image_size(left: i32, top: i32, right: i32, bottom: i32) -> Option<(i32, i32)> {
    let (w, h) = (right as i64 - left as i64, bottom as i64 - top as i64);
    let fits = w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE && w * h <= MAX_PIXELS;
    fits.then_some((w as i32, h as i32))
}

/// 그림이 없으면 Ok(None), 만들 수 없으면 사용자에게 보여 줄 문구.
unsafe fn render(drawing: &Drawing) -> std::result::Result<Option<Picture>, &'static str> {
    const FAILED: &str = "이미지를 만들지 못했습니다.";
    let Some(bounds) = drawing.bounds() else { return Ok(None) };
    let b = bounds.inflate(editor_window::px(MARGIN));
    let Some((w, h)) = image_size(b.left, b.top, b.right, b.bottom) else {
        return Err("그린 영역이 너무 넓어 이미지로 만들 수 없습니다.\n멀리 떨어진 선을 지우고 다시 시도하세요.");
    };

    let stride = (w as usize * 3 + 3) & !3;
    let mut dib = vec![0u8; HEADER_SIZE + stride * h as usize];
    let header = BITMAPINFOHEADER {
        biSize: HEADER_SIZE as u32,
        biWidth: w,
        biHeight: h,
        biPlanes: 1,
        biBitCount: 24,
        biCompression: BI_RGB.0,
        biSizeImage: (stride * h as usize) as u32,
        ..Default::default()
    };
    std::ptr::write_unaligned(dib.as_mut_ptr() as *mut BITMAPINFOHEADER, header);

    // 음수 stride: 이미지의 맨 윗줄이 버퍼의 마지막 줄
    let top_row = dib.as_mut_ptr().add(HEADER_SIZE + stride * (h as usize - 1)) as *const u8;
    let mut image: *mut GpBitmap = std::ptr::null_mut();
    let format = PIXEL_FORMAT_24BPP_RGB;
    if GdipCreateBitmapFromScan0(w, h, -(stride as i32), format, Some(top_row), &mut image) != Status(0) {
        return Err(FAILED);
    }
    let picture = Picture { image, dib };
    let mut g: *mut GpGraphics = std::ptr::null_mut();
    if GdipGetImageGraphicsContext(image as *mut GpImage, &mut g) != Status(0) {
        return Err(FAILED);
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipGraphicsClear(g, 0xFFFF_FFFF);
    for s in drawing.strokes() {
        draw_stroke(g, &s.points, s.color, s.width, Pt { x: b.left, y: b.top });
    }
    GdipFlush(g, FlushIntentionSync);
    GdipDeleteGraphics(g);
    Ok(Some(picture))
}

unsafe fn warn(owner: HWND, text: &str) {
    let name = app_info::to_wide(app_info::APP_NAME);
    let text = app_info::to_wide(text);
    MessageBoxW(owner, PCWSTR(text.as_ptr()), PCWSTR(name.as_ptr()), MB_ICONWARNING | MB_OK);
}

/// 이미지를 만든다. 그림이 없으면 조용히 None, 실패하면 알리고 None.
unsafe fn render_or_warn(owner: HWND, drawing: &Drawing) -> Option<Picture> {
    render(drawing).unwrap_or_else(|message| {
        warn(owner, message);
        None
    })
}

unsafe fn put_dib(owner: HWND, dib: &[u8]) -> Result<()> {
    let mem = GlobalAlloc(GMEM_MOVEABLE, dib.len())?;
    let fill_and_set = || -> Result<()> {
        let dst = GlobalLock(mem) as *mut u8;
        if dst.is_null() {
            return Err(Error::from_win32());
        }
        std::ptr::copy_nonoverlapping(dib.as_ptr(), dst, dib.len());
        let _ = GlobalUnlock(mem);
        OpenClipboard(owner)?;
        let set = EmptyClipboard().and_then(|_| SetClipboardData(CF_DIB, HANDLE(mem.0)).map(|_| ()));
        let _ = CloseClipboard();
        set
    };
    let result = fill_and_set();
    if result.is_err() {
        // 성공하면 메모리 소유권이 클립보드로 넘어가므로 실패했을 때만 해제한다
        let _ = GlobalFree(mem);
    }
    result
}

/// 그린 영역 전체를 클립보드에 이미지로 복사한다.
pub unsafe fn copy_to_clipboard(owner: HWND, drawing: &Drawing) {
    let Some(picture) = render_or_warn(owner, drawing) else { return };
    if put_dib(owner, &picture.dib).is_err() {
        warn(owner, "클립보드에 복사하지 못했습니다.\n다른 프로그램이 클립보드를 쓰고 있을 수 있습니다.");
    }
}

unsafe fn save_png(picture: &Picture, path: PCWSTR) -> bool {
    GdipSaveImageToFile(picture.image as *mut GpImage, path, &PNG_ENCODER, std::ptr::null()) == Status(0)
}

/// 저장할 파일을 묻고 그린 영역 전체를 PNG로 저장한다.
pub unsafe fn save_as_png(owner: HWND, drawing: &Drawing) {
    let Some(picture) = render_or_warn(owner, drawing) else { return };

    let t = GetLocalTime();
    let name = format!(
        "{}-{:04}{:02}{:02}-{:02}{:02}{:02}.png",
        app_info::APP_NAME, t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    );
    let mut path = [0u16; 1024];
    for (dst, src) in path.iter_mut().zip(name.encode_utf16()) {
        *dst = src;
    }
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: w!("PNG (*.png)\0*.png\0"),
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        lpstrDefExt: w!("png"),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !GetSaveFileNameW(&mut ofn).as_bool() {
        return;
    }
    if !save_png(&picture, PCWSTR(path.as_ptr())) {
        warn(owner, "PNG 파일을 저장하지 못했습니다.\n저장할 위치에 쓸 수 있는지 확인하세요.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::Stroke;
    use windows::Win32::Graphics::GdiPlus::{GdiplusShutdown, GdiplusStartup, GdiplusStartupInput};

    #[test]
    fn test_image_size_limits() {
        assert_eq!(image_size(-10, -10, 90, 40), Some((100, 50)));
        assert_eq!(image_size(0, 0, 40_000, 10), None);
        assert_eq!(image_size(0, 0, 20_000, 20_000), None);
        assert_eq!(image_size(i32::MIN, 0, i32::MAX, 10), None);
    }

    /// 실제 GDI+로 그려 DIB 방향(아래→위)과 색 순서, PNG 저장을 확인한다.
    #[test]
    fn test_render_dib_and_png() {
        unsafe {
            let mut token = 0usize;
            let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
            assert_eq!(GdiplusStartup(&mut token, &input, std::ptr::null_mut()), Status(0));

            assert!(render(&Drawing::default()).unwrap().is_none());

            // 원점에서 먼 곳의 위쪽에 빨간 가로선, 아래쪽에 파란 가로선
            let (ox, oy) = (5_000_000, -3_000_000);
            let mut d = Drawing::default();
            for (y, color) in [(0, 0x0000_00FF), (100, 0x00FF_0000)] {
                let points = vec![Pt { x: ox, y: oy + y }, Pt { x: ox + 60, y: oy + y }];
                d.add(Stroke::new(points, color, 8).unwrap());
            }
            let b = d.bounds().unwrap().inflate(editor_window::px(MARGIN));
            let pic = render(&d).unwrap().unwrap();
            let header = std::ptr::read_unaligned(pic.dib.as_ptr() as *const BITMAPINFOHEADER);
            let (w, h) = (header.biWidth as usize, header.biHeight as usize);
            let stride = (w * 3 + 3) & !3;
            let bgr = |x: i32, y: i32| {
                let (col, row) = ((x - b.left) as usize, (y - b.top) as usize);
                let i = HEADER_SIZE + stride * (h - 1 - row) + col * 3;
                [pic.dib[i], pic.dib[i + 1], pic.dib[i + 2]]
            };
            assert_eq!(bgr(ox + 30, oy), [0, 0, 255]);
            assert_eq!(bgr(ox + 30, oy + 100), [255, 0, 0]);
            assert_eq!(bgr(ox + 30, oy + 50), [255, 255, 255]);

            let path = std::env::temp_dir().join(format!("k2g_test_{}.png", std::process::id()));
            let wide = app_info::to_wide(path.to_str().unwrap());
            assert!(save_png(&pic, PCWSTR(wide.as_ptr())));
            let bytes = std::fs::read(&path).unwrap();
            let _ = std::fs::remove_file(&path);
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");

            drop(pic);
            GdiplusShutdown(token);
        }
    }
}
