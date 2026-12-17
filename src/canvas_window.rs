// 그림판 캔버스 창 모듈
// 흰 캔버스(자식 창)와, 반투명일 때 선만 불투명하게 보여 주는 잉크 오버레이 창
//
// 창 투명도는 창 전체에 같은 알파를 주므로 캔버스에 그린 선까지 흐려진다. 그래서 선은 항상
// 투명 배경 비트맵(Surface)에 그려 두고,
//   - 투명도 0%: 캔버스 WM_PAINT에서 흰 바탕 위에 합성한다
//   - 그 외: 캔버스는 흰색만 칠하고, 바로 위에 겹친 오버레이 창(픽셀 단위 알파)에 선을 올린다

use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Gdi::*,
            // GdiPlus에는 `Ok`라는 상수가 있어 glob으로 가져오면 Result의 Ok를 가린다
            GdiPlus::{
                CombineModeReplace, FlushIntentionSync, GdipCreateBitmapFromScan0, GdipCreatePen1,
                GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePen,
                GdipDisposeImage, GdipDrawCurve, GdipDrawLines, GdipFillEllipse, GdipFlush,
                GdipGetImageGraphicsContext, GdipGraphicsClear, GdipResetClip, GdipSetClipRectI,
                GdipSetPenEndCap, GdipSetPenLineJoin, GdipSetPenStartCap, GdipSetSmoothingMode,
                GpBitmap, GpBrush, GpGraphics, GpImage, GpPen, GpSolidFill, LineCapRound,
                LineJoinRound, PointF, SmoothingModeAntiAlias, Status, UnitPixel,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::Input::{
            Ime::{ImmAssociateContext, HIMC},
            KeyboardAndMouse::{
                GetKeyState, ReleaseCapture, SetCapture, SetFocus, VIRTUAL_KEY, VK_CONTROL,
                VK_DELETE, VK_SHIFT, VK_SPACE,
            },
        },
        UI::WindowsAndMessaging::*,
    },
};

use crate::drawing::{Bounds, Drawing, Pt, Stroke, View};
use crate::editor_window::{self, argb, px};
use crate::window_opacity;

const CANVAS_CLASS: PCWSTR = w!("k2g_canvas");
const INK_CLASS: PCWSTR = w!("k2g_ink_overlay");
const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E_200B;
// 지우개 반지름 (96 DPI 기준, 커서 비트맵 32px 안에 들어가야 한다)
const ERASER_RADIUS: i32 = 8;
// 이보다 덜 움직인 점은 버려 손떨림·계단을 줄인다 (px)
const MIN_POINT_STEP: i32 = 2;
// 휠 한 칸의 이동량 (96 DPI 기준)
const WHEEL_STEP: i32 = 60;
// 표면을 배경 위에 픽셀 단위 알파로 합성하는 방식
const BLEND: BLENDFUNCTION = BLENDFUNCTION {
    BlendOp: AC_SRC_OVER as u8,
    BlendFlags: 0,
    SourceConstantAlpha: 255,
    AlphaFormat: AC_SRC_ALPHA as u8,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Eraser,
    /// 캔버스를 끌어 옮긴다
    Hand,
}

enum Drag {
    /// 그리는 중인 선의 점들
    Draw(Vec<Pt>),
    Erase { last: Pt },
    /// 마지막 마우스 위치 (클라이언트 좌표)
    Pan { last: (i32, i32) },
}

/// 투명 배경(32bpp premultiplied) 비트맵과 그 위의 GDI+ 그래픽스
struct Surface {
    hdc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    image: *mut GpBitmap,
    g: *mut GpGraphics,
    w: i32,
    h: i32,
}

impl Surface {
    unsafe fn new(w: i32, h: i32) -> Option<Surface> {
        let bmi = BITMAPINFO {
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
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let hdc = CreateCompatibleDC(None);
        let old_bmp = SelectObject(hdc, HGDIOBJ(bmp.0));
        // 중간에 실패하면 Drop이 만든 것까지 정리한다
        let mut s =
            Surface { hdc, bmp, old_bmp, image: std::ptr::null_mut(), g: std::ptr::null_mut(), w, h };
        let scan0 = Some(bits as *const u8);
        if GdipCreateBitmapFromScan0(w, h, w * 4, PIXEL_FORMAT_32BPP_PARGB, scan0, &mut s.image) != Status(0)
            || GdipGetImageGraphicsContext(s.image as *mut GpImage, &mut s.g) != Status(0)
        {
            return None;
        }
        GdipSetSmoothingMode(s.g, SmoothingModeAntiAlias);
        Some(s)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.g.is_null() {
                GdipDeleteGraphics(self.g);
            }
            if !self.image.is_null() {
                GdipDisposeImage(self.image as *mut GpImage);
            }
            SelectObject(self.hdc, self.old_bmp);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let _ = DeleteDC(self.hdc);
        }
    }
}

struct Canvas {
    hwnd: HWND,
    overlay: HWND,
    eraser_cursor: HCURSOR,
    surface: Option<Surface>,
    /// 보는 위치나 그림이 바뀌어 전체를 다시 그려야 함
    stale: bool,
    drawing: Drawing,
    view: View,
    tool: Tool,
    color: u32,
    width: i32,
    drag: Option<Drag>,
    translucent: bool,
    overlay_shown: bool,
    /// 마지막으로 확인한 캔버스 원점 (화면 좌표)
    origin: Pt,
}

// 단일 인스턴스 앱이므로 모듈 전역으로 관리
static mut G_CANVAS: Option<Canvas> = None;

// ---------- 선 그리기 (화면·내보내기 공용) ----------

/// 선 하나를 그린다. `origin`은 그래픽스 (0,0)에 해당하는 캔버스 좌표.
pub unsafe fn draw_stroke(g: *mut GpGraphics, points: &[Pt], color: u32, width: i32, origin: Pt) {
    // i32로 먼저 빼야 원점에서 아주 먼 곳도 f32 오차 없이 그려진다
    let pts: Vec<PointF> = points
        .iter()
        .map(|p| PointF { X: (p.x - origin.x) as f32, Y: (p.y - origin.y) as f32 })
        .collect();
    let color = argb(COLORREF(color));
    let w = width as f32;
    if let [p] = pts[..] {
        let mut brush: *mut GpSolidFill = std::ptr::null_mut();
        if GdipCreateSolidFill(color, &mut brush) == Status(0) {
            GdipFillEllipse(g, brush as *mut GpBrush, p.X - w / 2.0, p.Y - w / 2.0, w, w);
            GdipDeleteBrush(brush as *mut GpBrush);
        }
        return;
    }
    let mut pen: *mut GpPen = std::ptr::null_mut();
    if GdipCreatePen1(color, w, UnitPixel, &mut pen) != Status(0) {
        return;
    }
    GdipSetPenStartCap(pen, LineCapRound);
    GdipSetPenEndCap(pen, LineCapRound);
    GdipSetPenLineJoin(pen, LineJoinRound);
    if pts.len() == 2 {
        GdipDrawLines(g, pen, pts.as_ptr(), 2);
    } else {
        GdipDrawCurve(g, pen, pts.as_ptr(), pts.len() as i32);
    }
    GdipDeletePen(pen);
}

impl Canvas {
    /// 캔버스 크기. 표면은 최소 1x1이어야 한다.
    unsafe fn size(&self) -> (i32, i32) {
        let mut rc = RECT::default();
        let _ = GetClientRect(self.hwnd, &mut rc);
        (rc.right.max(1), rc.bottom.max(1))
    }

    fn to_client(&self, b: Bounds) -> RECT {
        let o = self.view.offset;
        RECT { left: b.left - o.x, top: b.top - o.y, right: b.right - o.x, bottom: b.bottom - o.y }
    }

    fn surface_size(&self) -> Option<(i32, i32)> {
        self.surface.as_ref().map(|s| (s.w, s.h))
    }

    /// 필요하면 표면을 창 크기에 맞게 다시 만들고 전체를 그린다.
    unsafe fn ensure_rendered(&mut self) {
        let (w, h) = self.size();
        if self.surface_size() != Some((w, h)) {
            self.surface = None;
            self.surface = Surface::new(w, h);
            self.stale = true;
        }
        if self.stale {
            self.stale = false;
            self.render(RECT { left: 0, top: 0, right: w, bottom: h });
        }
    }

    /// `area`(클라이언트 좌표) 안만 지우고 다시 그린다.
    unsafe fn render(&self, area: RECT) {
        let Some(s) = self.surface.as_ref() else { return };
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        GdipSetClipRectI(s.g, area.left, area.top, w, h, CombineModeReplace);
        GdipGraphicsClear(s.g, 0);
        let o = self.view.offset;
        let visible = Bounds {
            left: area.left + o.x,
            top: area.top + o.y,
            right: area.right + o.x,
            bottom: area.bottom + o.y,
        };
        for stroke in self.drawing.strokes() {
            if stroke.bounds.intersects(&visible) {
                draw_stroke(s.g, &stroke.points, stroke.color, stroke.width, o);
            }
        }
        if let Some(Drag::Draw(points)) = self.drag.as_ref() {
            draw_stroke(s.g, points, self.color, self.width, o);
        }
        GdipResetClip(s.g);
        GdipFlush(s.g, FlushIntentionSync);
    }

    /// 표면의 `dirty` 부분(None이면 전체)을 화면에 반영한다.
    unsafe fn present(&self, dirty: Option<RECT>) {
        if !self.translucent {
            let _ = InvalidateRect(self.hwnd, dirty.as_ref().map(|r| r as *const RECT), false);
            return;
        }
        let Some(s) = self.surface.as_ref() else { return };
        let dirty = dirty.map(|r| RECT {
            left: r.left.clamp(0, s.w),
            top: r.top.clamp(0, s.h),
            right: r.right.clamp(0, s.w),
            bottom: r.bottom.clamp(0, s.h),
        });
        if dirty.is_some_and(|r| r.left >= r.right || r.top >= r.bottom) {
            return;
        }
        let pos = POINT { x: self.origin.x, y: self.origin.y };
        let size = SIZE { cx: s.w, cy: s.h };
        let src = POINT::default();
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: HDC::default(),
            pptDst: &pos,
            psize: &size,
            hdcSrc: s.hdc,
            pptSrc: &src,
            crKey: COLORREF(0),
            pblend: &BLEND,
            dwFlags: ULW_ALPHA,
            prcDirty: dirty.as_ref().map_or(std::ptr::null(), |r| r as *const RECT),
        };
        let _ = UpdateLayeredWindowIndirect(self.overlay, &info);
    }

    /// `area`(None이면 전체)를 다시 그려 화면에 반영한다.
    unsafe fn redraw(&mut self, area: Option<Bounds>) {
        match area {
            Some(b) => {
                let rc = self.to_client(b);
                self.render(rc);
                self.present(Some(rc));
            }
            None => {
                self.stale = true;
                self.ensure_rendered();
                self.present(None);
            }
        }
    }

    unsafe fn begin_drag(&mut self, x: i32, y: i32, pan: bool) {
        let pt = self.view.to_canvas(x, y);
        if pan || self.tool == Tool::Hand {
            self.drag = Some(Drag::Pan { last: (x, y) });
            return;
        }
        match self.tool {
            Tool::Pen => {
                self.drag = Some(Drag::Draw(vec![pt]));
                self.redraw_segment(&[pt]);
            }
            Tool::Eraser => {
                self.drag = Some(Drag::Erase { last: pt });
                self.erase(pt, pt);
            }
            Tool::Hand => {}
        }
    }

    unsafe fn move_drag(&mut self, x: i32, y: i32) {
        let pt = self.view.to_canvas(x, y);
        match self.drag.as_mut() {
            Some(Drag::Draw(points)) => {
                let last = points[points.len() - 1];
                if (pt.x - last.x).abs().max((pt.y - last.y).abs()) < MIN_POINT_STEP {
                    return;
                }
                points.push(pt);
                self.redraw_segment(&[last, pt]);
            }
            Some(Drag::Erase { last }) => {
                let from = std::mem::replace(last, pt);
                self.erase(from, pt);
            }
            Some(Drag::Pan { last }) => {
                let (from_x, from_y) = std::mem::replace(last, (x, y));
                if (from_x, from_y) != (x, y) {
                    self.pan(x - from_x, y - from_y);
                }
            }
            None => {}
        }
    }

    /// 그리는 동안에는 새 선분만 덧그린다. 펜을 떼면 곡선으로 다시 그린다.
    unsafe fn redraw_segment(&self, points: &[Pt]) {
        let Some(s) = self.surface.as_ref() else { return };
        draw_stroke(s.g, points, self.color, self.width, self.view.offset);
        GdipFlush(s.g, FlushIntentionSync);
        if let Some(area) = Bounds::of_points(points) {
            self.present(Some(self.to_client(area.inflate(self.width / 2 + 2))));
        }
    }

    unsafe fn erase(&mut self, from: Pt, to: Pt) {
        if let Some(area) = self.drawing.erase_along(from, to, px(ERASER_RADIUS)) {
            self.redraw(Some(area));
        }
    }

    unsafe fn pan(&mut self, dx: i32, dy: i32) {
        self.view.drag(dx, dy);
        self.redraw(None);
    }

    unsafe fn end_drag(&mut self) {
        match self.drag.take() {
            Some(Drag::Draw(points)) => {
                if let Some(stroke) = Stroke::new(points, self.color, self.width) {
                    let area = stroke.bounds;
                    self.drawing.add(stroke);
                    self.redraw(Some(area));
                }
            }
            Some(Drag::Erase { .. }) => self.drawing.end_erase(),
            Some(Drag::Pan { .. }) | None => {}
        }
    }

    unsafe fn cursor(&self) -> HCURSOR {
        let panning = matches!(self.drag, Some(Drag::Pan { .. }))
            || (self.drag.is_none() && (self.tool == Tool::Hand || key_down(VK_SPACE)));
        if panning {
            LoadCursorW(None, IDC_SIZEALL).unwrap_or_default()
        } else if self.tool == Tool::Eraser && !self.eraser_cursor.is_invalid() {
            self.eraser_cursor
        } else {
            LoadCursorW(None, IDC_CROSS).unwrap_or_default()
        }
    }

    unsafe fn hide_overlay(&mut self) {
        if self.overlay_shown {
            self.overlay_shown = false;
            let _ = ShowWindow(self.overlay, SW_HIDE);
        }
    }
}

unsafe fn key_down(vk: VIRTUAL_KEY) -> bool {
    (GetKeyState(vk.0 as i32) as u16 & 0x8000) != 0
}

/// 지우개 크기의 원 모양 커서. 화면색을 반전해 어떤 배경에서도 보인다.
unsafe fn create_eraser_cursor(hinstance: HINSTANCE) -> HCURSOR {
    const N: i32 = 32;
    let radius = px(ERASER_RADIUS).min(N / 2 - 1) as f64;
    let and_mask = [0xFFu8; (N * N / 8) as usize];
    let mut xor_mask = [0u8; (N * N / 8) as usize];
    for y in 0..N {
        for x in 0..N {
            let d = ((x - N / 2) as f64).hypot((y - N / 2) as f64);
            if (d - radius).abs() < 0.6 {
                xor_mask[(y * N / 8 + x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
    }
    let (and_ptr, xor_ptr) = (and_mask.as_ptr() as *const _, xor_mask.as_ptr() as *const _);
    CreateCursor(hinstance, N / 2, N / 2, N, N, and_ptr, xor_ptr).unwrap_or_default()
}

// ---------- 공개 함수 ----------

/// 숨겨진 캔버스와 잉크 오버레이를 만든다. 실패하면 null 핸들.
pub unsafe fn create(parent: HWND) -> HWND {
    let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
    let canvas_class = WNDCLASSW {
        lpfnWndProc: Some(canvas_wnd_proc),
        hInstance: hinstance,
        lpszClassName: CANVAS_CLASS,
        ..Default::default()
    };
    RegisterClassW(&canvas_class);
    let ink_class = WNDCLASSW {
        lpfnWndProc: Some(ink_wnd_proc),
        hInstance: hinstance,
        lpszClassName: INK_CLASS,
        ..Default::default()
    };
    RegisterClassW(&ink_class);

    let Ok(hwnd) = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        CANVAS_CLASS,
        None,
        WS_CHILD | WS_CLIPSIBLINGS,
        0,
        editor_window::toolbar_height(),
        1,
        1,
        parent,
        None,
        hinstance,
        None,
    ) else {
        return HWND(0 as _);
    };
    // 한글 IME가 켜져 있어도 P·E 같은 단축키를 그대로 받는다
    ImmAssociateContext(hwnd, HIMC::default());

    // 마우스는 통과시켜(TRANSPARENT) 아래 캔버스가 받는다
    let overlay = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        INK_CLASS,
        None,
        WS_POPUP,
        0,
        0,
        1,
        1,
        parent,
        None,
        hinstance,
        None,
    )
    .unwrap_or_default();

    G_CANVAS = Some(Canvas {
        hwnd,
        overlay,
        eraser_cursor: create_eraser_cursor(hinstance),
        surface: None,
        stale: true,
        drawing: Drawing::default(),
        view: View::default(),
        tool: Tool::Pen,
        color: 0,
        width: 1,
        drag: None,
        translucent: false,
        overlay_shown: false,
        origin: Pt::default(),
    });
    hwnd
}

pub unsafe fn tool() -> Tool {
    G_CANVAS.as_ref().map_or(Tool::Pen, |c| c.tool)
}

pub unsafe fn set_tool(tool: Tool) {
    if let Some(c) = G_CANVAS.as_mut() {
        c.tool = tool;
        update_cursor(c.hwnd);
    }
}

/// 앞으로 그릴 선의 색(COLORREF 값)과 굵기(DPI를 반영한 px).
pub unsafe fn set_pen(color: u32, width: i32) {
    if let Some(c) = G_CANVAS.as_mut() {
        c.color = color;
        c.width = width.max(1);
    }
}

pub unsafe fn drawing() -> Option<&'static Drawing> {
    G_CANVAS.as_ref().map(|c| &c.drawing)
}

/// 창이 반투명한지 알린다. 선을 보여 주는 곳(캔버스/오버레이)이 바뀐다.
pub unsafe fn set_translucent(translucent: bool) {
    let Some(c) = G_CANVAS.as_mut() else { return };
    if c.translucent != translucent {
        c.translucent = translucent;
        let _ = InvalidateRect(c.hwnd, None, false);
        sync(false);
    }
}

/// 캔버스의 위치·크기·표시 여부에 오버레이를 맞춘다. 메인 창이 움직이거나 보이고 숨을 때마다 호출한다.
/// `keep_on_screen`이면(테두리를 끌어 크기를 바꾸는 중) 그림을 화면의 같은 자리에 둔다.
pub unsafe fn sync(keep_on_screen: bool) {
    let Some(c) = G_CANVAS.as_mut() else { return };
    // IsWindowVisible은 부모까지 모두 보일 때만 true
    let minimized = IsIconic(GetParent(c.hwnd).unwrap_or_default()).as_bool();
    if minimized || !IsWindowVisible(c.hwnd).as_bool() {
        c.hide_overlay();
        return;
    }
    let mut pt = POINT::default();
    let _ = ClientToScreen(c.hwnd, &mut pt);
    let origin = Pt { x: pt.x, y: pt.y };
    let moved = origin != c.origin;
    if moved && keep_on_screen {
        c.view.keep_on_screen(c.origin, origin);
        c.stale = true;
        let _ = InvalidateRect(c.hwnd, None, false);
    }
    c.origin = origin;

    if !c.translucent {
        c.hide_overlay();
        return;
    }
    if c.stale || !c.overlay_shown || c.surface_size() != Some(c.size()) {
        c.ensure_rendered();
        c.present(None);
    } else if moved {
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let _ = SetWindowPos(c.overlay, None, origin.x, origin.y, 0, 0, flags);
    }
    if !c.overlay_shown {
        c.overlay_shown = true;
        let _ = ShowWindow(c.overlay, SW_SHOWNOACTIVATE);
        // 투명도 슬라이더를 움직여 오버레이가 처음 나타날 때 슬라이더를 덮지 않게 한다
        window_opacity::raise_slider();
    }
}

/// DPI가 바뀌면 지우개 커서 크기를 다시 맞춘다.
pub unsafe fn refresh_dpi() {
    if let Some(c) = G_CANVAS.as_mut() {
        let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let old = std::mem::replace(&mut c.eraser_cursor, create_eraser_cursor(hinstance));
        let _ = DestroyCursor(old);
    }
}

/// 종료 시 자원 해제. GDI+를 끝내기 전에 호출해야 한다.
pub unsafe fn cleanup() {
    if let Some(c) = G_CANVAS.take() {
        let _ = DestroyWindow(c.overlay);
        let _ = DestroyCursor(c.eraser_cursor);
    }
}

// ---------- 창 프로시저 ----------

unsafe extern "system" fn ink_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let screen = BeginPaint(hwnd, &mut ps);
    if let Some(c) = G_CANVAS.as_mut() {
        let r = ps.rcPaint;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let white = HBRUSH(GetStockObject(WHITE_BRUSH).0);
        if !c.translucent {
            c.ensure_rendered();
        }
        match c.surface.as_ref() {
            Some(s) if !c.translucent && w > 0 && h > 0 => {
                // 흰 바탕과 선을 메모리 DC에서 합쳐 깜빡임 없이 복사한다
                let hdc = CreateCompatibleDC(screen);
                let bmp = CreateCompatibleBitmap(screen, w, h);
                let old = SelectObject(hdc, HGDIOBJ(bmp.0));
                FillRect(hdc, &RECT { left: 0, top: 0, right: w, bottom: h }, white);
                let _ = GdiAlphaBlend(hdc, 0, 0, w, h, s.hdc, r.left, r.top, w, h, BLEND);
                let _ = BitBlt(screen, r.left, r.top, w, h, hdc, 0, 0, SRCCOPY);
                SelectObject(hdc, old);
                let _ = DeleteObject(HGDIOBJ(bmp.0));
                let _ = DeleteDC(hdc);
            }
            _ => {
                FillRect(screen, &r, white);
            }
        }
    }
    let _ = EndPaint(hwnd, &ps);
}

/// 단축키를 처리했으면 true. 도구·복사·저장은 상단바 버튼과 같은 명령을 부모에 보낸다.
unsafe fn on_key(hwnd: HWND, vk: VIRTUAL_KEY, repeat: bool) -> bool {
    let Some(c) = G_CANVAS.as_mut() else { return false };
    // 드래그 중에는 그리던 선과 실행 취소 순서가 꼬이지 않게 무시한다
    if c.drag.is_some() {
        return false;
    }
    let ctrl = key_down(VK_CONTROL);
    let changed = match (ctrl, vk.0 as u8) {
        _ if vk == VK_SPACE => {
            if !repeat {
                update_cursor(hwnd);
            }
            return true;
        }
        (false, _) if vk == VK_DELETE => c.drawing.clear(),
        (true, b'Z') if key_down(VK_SHIFT) => c.drawing.redo(),
        (true, b'Z') => c.drawing.undo(),
        (true, b'Y') => c.drawing.redo(),
        (false, b'P') => return send_command(hwnd, editor_window::IDC_PEN, repeat),
        (false, b'E') => return send_command(hwnd, editor_window::IDC_ERASER, repeat),
        (false, b'H') => return send_command(hwnd, editor_window::IDC_HAND_TOOL, repeat),
        (true, b'C') => return send_command(hwnd, editor_window::IDC_COPY_IMAGE, repeat),
        (true, b'S') => return send_command(hwnd, editor_window::IDC_SAVE_IMAGE, repeat),
        _ => return false,
    };
    if changed {
        c.redraw(None);
    }
    true
}

unsafe fn send_command(hwnd: HWND, command: u32, repeat: bool) -> bool {
    if !repeat {
        let parent = GetParent(hwnd).unwrap_or_default();
        let wparam = WPARAM((BN_CLICKED as usize) << 16 | command as usize);
        SendMessageW(parent, WM_COMMAND, wparam, LPARAM(hwnd.0 as isize));
    }
    true
}

/// 마우스가 캔버스 위에 있으면 커서 모양을 바로 바꾼다.
unsafe fn update_cursor(hwnd: HWND) {
    let mut pt = POINT::default();
    if GetCursorPos(&mut pt).is_ok() && WindowFromPoint(pt) == hwnd {
        if let Some(c) = G_CANVAS.as_ref() {
            SetCursor(c.cursor());
        }
    }
}

unsafe extern "system" fn canvas_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
            let _ = SetFocus(hwnd);
            let Some(c) = G_CANVAS.as_mut() else { return LRESULT(0) };
            if c.drag.is_none() {
                c.ensure_rendered();
                c.begin_drag(x, y, msg == WM_MBUTTONDOWN || key_down(VK_SPACE));
                SetCapture(hwnd);
                update_cursor(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some(c) = G_CANVAS.as_mut() {
                c.move_drag(x, y);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_MBUTTONUP => {
            // 마무리는 WM_CAPTURECHANGED 한 곳에서 한다 (다른 창이 캡처를 가져간 경우와 같은 경로)
            let _ = ReleaseCapture();
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if let Some(c) = G_CANVAS.as_mut() {
                c.end_drag();
            }
            update_cursor(hwnd);
            LRESULT(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let step = delta * px(WHEEL_STEP) / WHEEL_DELTA as i32;
            if let Some(c) = G_CANVAS.as_mut().filter(|c| c.drag.is_none()) {
                if msg == WM_MOUSEHWHEEL {
                    c.pan(-step, 0);
                } else if key_down(VK_SHIFT) {
                    c.pan(step, 0);
                } else {
                    c.pan(0, step);
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => {
            if let Some(c) = G_CANVAS.as_ref() {
                SetCursor(c.cursor());
            }
            LRESULT(1)
        }
        WM_KEYDOWN => {
            let repeat = lparam.0 & (1 << 30) != 0;
            if on_key(hwnd, VIRTUAL_KEY(wparam.0 as u16), repeat) {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYUP if wparam.0 as u16 == VK_SPACE.0 => {
            update_cursor(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
