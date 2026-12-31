// Scroll Lock·Pause 키로 Windows 볼륨을 조절하는 모듈
//
// RegisterHotKey는 키를 가로채도 Scroll Lock 켜짐 상태가 함께 바뀐다 (Excel 방향키 동작 등에 영향).
// 저수준 키보드 훅으로 키 누름 자체를 막는다. 훅은 기능이 켜져 있는 동안에만 설치한다.

use windows::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_PAUSE, VK_RWIN, VK_SCROLL, VK_SHIFT,
        },
        WindowsAndMessaging::*,
    },
};

/// 볼륨 한 단계 변경 요청. wparam = `APPCOMMAND_VOLUME_*`
pub const WM_VOLUME_STEP: u32 = WM_APP + 2;

// WM_APPCOMMAND 명령 값 (windows 크레이트의 현재 기능 구성에 미노출)
const APPCOMMAND_VOLUME_DOWN: u32 = 9;
const APPCOMMAND_VOLUME_UP: u32 = 10;

static mut G_HOOK: Option<HHOOK> = None;
static mut G_HWND: HWND = HWND(std::ptr::null_mut());

/// 볼륨 키를 켠다. `hwnd`가 `WM_VOLUME_STEP`을 받는다. 훅 설치에 실패하면 false.
pub unsafe fn enable(hwnd: HWND) -> bool {
    if G_HOOK.is_some() {
        return true;
    }
    let Ok(module) = GetModuleHandleW(None) else {
        return false;
    };
    G_HWND = hwnd;
    G_HOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), HINSTANCE::from(module), 0).ok();
    G_HOOK.is_some()
}

pub unsafe fn disable() {
    if let Some(hook) = G_HOOK.take() {
        let _ = UnhookWindowsHookEx(hook);
    }
}

/// 키보드의 볼륨 키를 누른 것처럼 Windows 볼륨을 한 단계 바꾼다.
/// 셸이 처리하므로 바뀌는 폭과 볼륨 표시도 볼륨 키와 같다.
pub unsafe fn step(hwnd: HWND, command: WPARAM) {
    let lparam = LPARAM((command.0 as isize) << 16);
    DefWindowProcW(hwnd, WM_APPCOMMAND, WPARAM(hwnd.0 as usize), lparam);
}

fn volume_command(vk: u32) -> Option<u32> {
    match vk {
        vk if vk == VK_SCROLL.0 as u32 => Some(APPCOMMAND_VOLUME_DOWN),
        vk if vk == VK_PAUSE.0 as u32 => Some(APPCOMMAND_VOLUME_UP),
        _ => None,
    }
}

/// Win+Pause(시스템 정보) 같은 조합은 원래 동작에 맡긴다.
unsafe fn modifier_down() -> bool {
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
        .iter()
        .any(|vk| GetAsyncKeyState(vk.0 as i32) < 0)
}

/// 모든 키 입력이 거쳐 가므로 요청만 보내고 바로 돌려준다.
/// 키를 누르고 있으면 반복 입력마다 볼륨이 계속 바뀐다. 키를 떼는 입력은 막지 않는다.
unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam.0 as u32 == WM_KEYDOWN {
        let key = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if let Some(command) = volume_command(key.vkCode) {
            if !modifier_down() {
                let _ = PostMessageW(G_HWND, WM_VOLUME_STEP, WPARAM(command as usize), LPARAM(0));
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_only_scroll_lock_and_pause_change_volume() {
        assert_eq!(volume_command(0x91), Some(APPCOMMAND_VOLUME_DOWN));
        assert_eq!(volume_command(0x13), Some(APPCOMMAND_VOLUME_UP));
        assert_eq!(volume_command('A' as u32), None);
    }
}
