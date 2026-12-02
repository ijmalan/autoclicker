use crate::config::MouseButton;

#[cfg(windows)]
mod win {
    use super::MouseButton;
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{CloseHandle, POINT};
    use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
        KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MOUSEEVENTF_ABSOLUTE,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
        MOUSEINPUT, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowTextW,
        GetWindowThreadProcessId, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    #[link(name = "user32")]
    extern "system" {
        fn MessageBeep(utype: u32) -> i32;
    }

    pub struct HighResTimerGuard;

    impl HighResTimerGuard {
        pub fn new() -> Self {
            unsafe {
                timeBeginPeriod(1);
            }
            Self
        }
    }

    impl Drop for HighResTimerGuard {
        fn drop(&mut self) {
            unsafe {
                timeEndPeriod(1);
            }
        }
    }

    pub fn set_prevent_sleep(enable: bool) {
        unsafe {
            if enable {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
            } else {
                SetThreadExecutionState(ES_CONTINUOUS);
            }
        }
    }

    pub fn get_cursor_pos() -> (i32, i32) {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            if GetCursorPos(&mut pt) != 0 {
                (pt.x, pt.y)
            } else {
                (0, 0)
            }
        }
    }

    pub fn get_pixel_rgb(x: i32, y: i32) -> Option<(u8, u8, u8)> {
        unsafe {
            let hdc = GetDC(std::ptr::null_mut());
            if hdc.is_null() {
                return None;
            }
            let color = GetPixel(hdc, x, y);
            ReleaseDC(std::ptr::null_mut(), hdc);
            if color == 0xFFFF_FFFF {
                return None;
            }
            let r = (color & 0xFF) as u8;
            let g = ((color >> 8) & 0xFF) as u8;
            let b = ((color >> 16) & 0xFF) as u8;
            Some((r, g, b))
        }
    }

    pub fn get_foreground_window_title() -> String {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return String::new();
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len <= 0 {
                return String::new();
            }
            String::from_utf16_lossy(&buf[..len as usize])
        }
    }

    pub fn get_foreground_process_name() -> String {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return String::new();
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return String::new();
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return String::new();
            }
            let mut buf = [0u16; 512];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(handle);
            if ok == 0 || size == 0 {
                return String::new();
            }
            let full_path = String::from_utf16_lossy(&buf[..size as usize]);
            std::path::Path::new(&full_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string()
        }
    }

    pub fn play_finish_beep() {
        unsafe {
            MessageBeep(0x0000_0040);
        }
    }

    pub fn is_key_down(vk: u16) -> bool {
        if vk == 0 {
            return false;
        }
        unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    }

    fn send_inputs(inputs: &[INPUT]) {
        if inputs.is_empty() {
            return;
        }
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            );
        }
    }

    fn make_mouse_input(dx: i32, dy: i32, flags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn normalize_virtual_coords(x: i32, y: i32) -> (i32, i32) {
        unsafe {
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);

            let nx = (((x - vx) as f64 / (vw - 1).max(1) as f64) * 65535.0)
                .round()
                .clamp(0.0, 65535.0) as i32;
            let ny = (((y - vy) as f64 / (vh - 1).max(1) as f64) * 65535.0)
                .round()
                .clamp(0.0, 65535.0) as i32;
            (nx, ny)
        }
    }

    pub fn move_mouse_abs(x: i32, y: i32) {
        let (nx, ny) = normalize_virtual_coords(x, y);
        let input = make_mouse_input(
            nx,
            ny,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        );
        send_inputs(&[input]);
    }

    fn button_flags(button: MouseButton) -> (u32, u32) {
        match button {
            MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        }
    }

    pub fn mouse_down(button: MouseButton) {
        let (down, _) = button_flags(button);
        send_inputs(&[make_mouse_input(0, 0, down)]);
    }

    pub fn mouse_up(button: MouseButton) {
        let (_, up) = button_flags(button);
        send_inputs(&[make_mouse_input(0, 0, up)]);
    }

    fn is_extended_vk(vk: u16) -> bool {
        matches!(
            vk,
            0x21..=0x28 | // PageUp, PageDown, End, Home, Arrows
            0x2D | 0x2E | // Insert, Delete
            0x5B | 0x5C | // LWin, RWin
            0x6F |        // Numpad Divide
            0xA3 | 0xA5   // RControl, RMenu
        )
    }

    fn make_key_input(vk: u16, key_up: bool) -> INPUT {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        let mut flags = 0u32;
        if is_extended_vk(vk) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if key_up {
            flags |= KEYEVENTF_KEYUP;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    pub fn send_key_combo(vk: u16, ctrl: bool, alt: bool, shift: bool) {
        if vk == 0 {
            return;
        }
        let mut inputs = Vec::with_capacity(8);
        if ctrl {
            inputs.push(make_key_input(VK_CONTROL, false));
        }
        if alt {
            inputs.push(make_key_input(VK_MENU, false));
        }
        if shift {
            inputs.push(make_key_input(VK_SHIFT, false));
        }
        inputs.push(make_key_input(vk, false));
        inputs.push(make_key_input(vk, true));
        if shift {
            inputs.push(make_key_input(VK_SHIFT, true));
        }
        if alt {
            inputs.push(make_key_input(VK_MENU, true));
        }
        if ctrl {
            inputs.push(make_key_input(VK_CONTROL, true));
        }
        send_inputs(&inputs);
    }
}

#[cfg(not(windows))]
mod win {
    use super::MouseButton;

    pub struct HighResTimerGuard;
    impl HighResTimerGuard {
        pub fn new() -> Self {
            Self
        }
    }
    pub fn set_prevent_sleep(_enable: bool) {}
    pub fn get_cursor_pos() -> (i32, i32) {
        (0, 0)
    }
    pub fn get_pixel_rgb(_x: i32, _y: i32) -> Option<(u8, u8, u8)> {
        None
    }
    pub fn get_foreground_window_title() -> String {
        String::new()
    }
    pub fn get_foreground_process_name() -> String {
        String::new()
    }
    pub fn play_finish_beep() {}
    pub fn is_key_down(_vk: u16) -> bool {
        false
    }
    pub fn move_mouse_abs(_x: i32, _y: i32) {}
    pub fn mouse_down(_button: MouseButton) {}
    pub fn mouse_up(_button: MouseButton) {}
    pub fn send_key_combo(_vk: u16, _ctrl: bool, _alt: bool, _shift: bool) {}
}

pub use win::{
    get_cursor_pos, get_foreground_process_name, get_foreground_window_title, get_pixel_rgb,
    is_key_down, mouse_down, mouse_up, move_mouse_abs, play_finish_beep, send_key_combo,
    set_prevent_sleep, HighResTimerGuard,
};
