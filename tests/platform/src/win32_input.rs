// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Shared Win32 posting for backend probes and the public VMNL input driver.

#[cfg(target_os = "windows")]
use serde_json::Value;

pub(crate) fn virtual_key(scancode: u16) -> Option<u16> {
    match scancode {
        0x2a => Some(0xa0),  // VK_LSHIFT
        0x36 => Some(0xa1),  // VK_RSHIFT
        0x145 => Some(0x90), // VK_NUMLOCK
        _ => None,
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn post(action: &Value) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MOUSEINPUT,
    };
    let code = action["code"]
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .ok_or("Win32 code out of range")?;
    let down = action["down"] == true;
    let input = if action["kind"] == "mouse" {
        let (flags, data) = mouse_button(code, down)?;
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    mouseData: data,
                    ..MOUSEINPUT::default()
                },
            },
        }
    } else {
        let unicode = action["kind"] == "text";
        let pause = action["pause"] == true;
        // Scan-only injection can leave right Shift's side state and Num Lock's toggle
        // state unchanged even when GLFW receives the corresponding key callbacks.
        let virtual_key = (!unicode).then(|| virtual_key(code)).flatten();
        let flags = if unicode {
            KEYEVENTF_UNICODE
        } else if pause || virtual_key.is_some() {
            0
        } else {
            KEYEVENTF_SCANCODE
        } | if !unicode && !pause && code & 0x100 != 0 {
            KEYEVENTF_EXTENDEDKEY
        } else {
            0
        } | if down { 0 } else { KEYEVENTF_KEYUP };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: if pause {
                        0x13
                    } else {
                        virtual_key.unwrap_or(0)
                    },
                    wScan: if unicode { code } else { code & 0xff },
                    dwFlags: flags,
                    ..KEYBDINPUT::default()
                },
            },
        }
    };
    let size = i32::try_from(std::mem::size_of::<INPUT>()).map_err(|e| e.to_string())?;
    // SAFETY: One initialized INPUT is live for the call and `size` is its exact ABI size.
    if unsafe { SendInput(1, &raw const input, size) } == 1 {
        Ok(())
    } else {
        Err(format!("SendInput: {}", std::io::Error::last_os_error()))
    }
}

pub(crate) fn mouse_button(code: u16, down: bool) -> Result<(u32, u32), String> {
    // Win32 MOUSEEVENTF flags and XBUTTON data; indices follow the GLFW button order.
    // Reject extra buttons: Win32's GLFW backend has no mapping for buttons 6–8.
    match (code, down) {
        (0, true) => Ok((0x0002, 0)),
        (0, false) => Ok((0x0004, 0)),
        (1, true) => Ok((0x0008, 0)),
        (1, false) => Ok((0x0010, 0)),
        (2, true) => Ok((0x0020, 0)),
        (2, false) => Ok((0x0040, 0)),
        (3, true) => Ok((0x0080, 1)),
        (3, false) => Ok((0x0100, 1)),
        (4, true) => Ok((0x0080, 2)),
        (4, false) => Ok((0x0100, 2)),
        _ => Err(format!("no Win32 mouse mapping for button index {code}")),
    }
}

pub(crate) fn mouse_scroll(x: i32, y: i32) -> Result<(u32, u32), String> {
    // One GLFW-axis unit becomes one Win32 wheel notch. GLFW negates WM_MOUSEHWHEEL,
    // so horizontal native deltas must have the opposite sign to the requested offset.
    let (flags, delta): (u32, i32) = match (x, y) {
        (0, 1) => (0x0800, 120),
        (0, -1) => (0x0800, -120),
        (1, 0) => (0x1000, -120),
        (-1, 0) => (0x1000, 120),
        _ => {
            return Err(format!(
                "expected one Win32 scroll axis unit, got ({x}, {y})"
            ))
        }
    };
    Ok((flags, u32::from_ne_bytes(delta.to_ne_bytes())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_units_preserve_glfw_directions_and_signed_win32_payloads() {
        // Literal native ABI values independently specify both flags and signed payloads.
        for (x, y, expected) in [
            (0, 1, (0x0800, 120)),
            (0, -1, (0x0800, 0xffff_ff88)),
            (1, 0, (0x1000, 0xffff_ff88)),
            (-1, 0, (0x1000, 120)),
        ] {
            assert_eq!(mouse_scroll(x, y), Ok(expected), "offset ({x}, {y})");
        }
        for (x, y) in [
            (0, 0),
            (1, 1),
            (2, 0),
            (0, -2),
            (i32::MIN, 0),
            (0, i32::MAX),
        ] {
            assert!(mouse_scroll(x, y).is_err(), "invalid offset ({x}, {y})");
        }
    }

    #[test]
    fn mouse_buttons_have_distinct_flags_or_xbutton_data_and_reject_missing_mappings() {
        assert_eq!(mouse_button(0, true), Ok((2, 0)));
        assert_eq!(mouse_button(0, false), Ok((4, 0)));
        assert_eq!(mouse_button(1, true), Ok((8, 0)));
        assert_eq!(mouse_button(1, false), Ok((16, 0)));
        assert_eq!(mouse_button(2, true), Ok((32, 0)));
        assert_eq!(mouse_button(2, false), Ok((64, 0)));
        assert_eq!(mouse_button(3, true), Ok((128, 1)));
        assert_eq!(mouse_button(4, false), Ok((256, 2)));
        for button in [5, 6, 7, u16::MAX] {
            assert!(mouse_button(button, true).is_err());
            assert!(mouse_button(button, false).is_err());
        }
        assert_eq!(virtual_key(0x2a), Some(0xa0));
        assert_eq!(virtual_key(0x36), Some(0xa1));
        assert_eq!(virtual_key(0x145), Some(0x90));
        assert_eq!(virtual_key(0x1e), None);
    }
}
