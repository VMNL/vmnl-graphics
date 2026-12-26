// SPDX-FileCopyrightText: 2026 Naouel Bouhali
// SPDX-License-Identifier: MIT

//! Win32 OS injection outside the standalone, backend-independent public input client.

use super::common_input_scenarios::{self as scenarios, InputInjector};
use super::native_input_process::ClientProcess;
use super::native_input_report::InputTestReport;
use super::win32_input;
use super::win32_input_plan::{self as plan, BUTTONS, KEYS};
use serde_json::{json, Value};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::process::Command;
use std::time::Duration;
use vmnl_graphics::{Key, Modifiers, MouseButton};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, SendInput, INPUT, INPUT_0, INPUT_MOUSE,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_WHEEL, MOUSEINPUT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId,
    IsWindow, SetCursorPos, SetForegroundWindow,
};

const TIMEOUT: Duration = Duration::from_secs(5);
const ENVIRONMENT: &str = "Win32 / Vulkan / SendInput";
const LOCKS: [(i32, u16); 3] = [(0x14, 0x3a), (0x90, 0x145), (0x91, 0x46)];

pub(super) fn run() -> Result<(), String> {
    let _guard = vmnl_gpu_tests::gpu_test_guard();
    let mut report = plan::plan();
    let mut observations = json!({});
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        run_scenarios(&mut report, &mut observations)
    }));
    let mut value = report.json("win32-public-input");
    value["evidence"] = json!("win32-sendinput");
    value["workload_version"] = json!(1);
    value["environment"] = observations;
    value["scope"] = json!("issue-105-preparation; full Windows qualification is incomplete");
    // Missing native fixtures must prevent a report from qualifying the full profile.
    value["qualified"] = json!(false);
    value["driver_succeeded"] = json!(matches!(&outcome, Ok(Ok(()))));
    let encoded = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
    eprintln!(
        "{}",
        report.render_for(
            "VMNL INPUT TEST — WIN32",
            "SendInput → Windows → public VMNL Event / Input"
        )
    );
    // The launcher always supplies a durable path, including for failed runs.
    let path = std::env::var_os("VMNL_INPUT_REPORT")
        .ok_or("VMNL_INPUT_REPORT is unset; use just input-test-vmnl win32")?;
    std::fs::write(path, encoded)
        .map_err(|error| format!("could not preserve Win32 report: {error}"))?;
    match outcome {
        Ok(result) => result.and_then(|()| {
            Err(
                "issue #105 remains incomplete; see NOT RUN rows in the qualification report"
                    .into(),
            )
        }),
        Err(payload) => resume_unwind(payload),
    }
}

fn run_scenarios(report: &mut InputTestReport, observations: &mut Value) -> Result<(), String> {
    let (mut injector, mut client) = report.run(
        "Environment",
        ENVIRONMENT,
        "Readiness",
        || -> Result<(Injector, ClientProcess), String> {
            let mut injector = Injector::new()?;
            *observations = json!({
                "injector": "SendInput / shared repository Win32 adapter v1",
                "driver_layout": injector.layout,
                "initial_locks": injector.initial_locks,
                "backend_observations": [],
            });
            let executable =
                std::env::var_os("VMNL_INPUT_CLIENT").ok_or("VMNL_INPUT_CLIENT is unset")?;
            let mut command = Command::new(executable);
            for variable in [
                "DISPLAY",
                "WAYLAND_DISPLAY",
                "WAYLAND_SOCKET",
                "XDG_SESSION_TYPE",
                "WAYLAND_DEBUG",
            ] {
                command.env_remove(variable);
            }
            let mut client = ClientProcess::spawn(&mut command)?;
            let title = format!("VMNL input client {}", client.id());
            client.expect(&format!("MAPPED\t4\t{title}"), TIMEOUT + TIMEOUT)?;
            injector.attach(&title, client.id())?;
            injector.move_to(120, 100)?;
            client.send("START")?;
            let hello = client.receive(TIMEOUT + TIMEOUT)?;
            let fields: Vec<_> = hello.split('\t').collect();
            if fields.len() != 5 || fields[..3] != ["HELLO", "4", title.as_str()] {
                return Err(format!("invalid Win32 client greeting: {hello:?}"));
            }
            for coordinate in &fields[3..] {
                if !coordinate.parse::<f64>().is_ok_and(f64::is_finite) {
                    return Err("non-finite client cursor position".into());
                }
            }
            injector.require_focus()?;
            observations["backend_observations"] = json!([{
                "observed_backend": "win32", "client_pid": client.id(),
                "window_title": title, "window_handle": format!("{:p}", injector.window),
                "evidence": "FindWindowW + matching GetWindowThreadProcessId + foreground identity",
            }]);
            observations["client_layout"] = json!(injector.layout);
            Ok((injector, client))
        },
    )?;
    // Explicit cleanup runs on returned errors. Drop also releases owned inputs during unwinding.
    let result = keyboard_and_mouse(report, &mut client, &mut injector);
    let cleanup = report.run(
        "Environment",
        ENVIRONMENT,
        "Input and lock restoration",
        || injector.restore(),
    );
    let shutdown = if result.is_ok() && cleanup.is_ok() {
        report.run("Environment", ENVIRONMENT, "Client shutdown", || {
            client.finish(TIMEOUT)
        })
    } else {
        Ok(()) // ClientProcess::drop kills/reaps an interrupted client and drains its pipes.
    };
    result.and(cleanup).and(shutdown)
}

fn keyboard_and_mouse(
    report: &mut InputTestReport,
    client: &mut ClientProcess,
    injector: &mut Injector,
) -> Result<(), String> {
    injector.set_locks([false; 3])?;
    for fixture in KEYS {
        let Some(code) = fixture.code else { continue };
        if matches!(
            fixture.key,
            Key::LeftSuper | Key::RightSuper | Key::PrintScreen
        ) {
            continue;
        }
        let name = format!("{:?}", fixture.key);
        for pressed in [true, false] {
            let (action, checks) = if pressed {
                ("KEY_PRESS", &["Press", "Press input states"][..])
            } else {
                ("KEY_RELEASE", &["Release", "Release input states"][..])
            };
            injector.require_focus()?;
            client.observe(
                report,
                "Keyboard",
                &name,
                checks,
                &format!("{action}\t{name}"),
                || injector.key(code, pressed, fixture.key == Key::Pause),
            )?;
        }
        client.observe(
            report,
            "Keyboard",
            &name,
            &["Scancode"],
            &format!("KEY_MAPPING\t{name}"),
            || Ok(()),
        )?;
        injector.set_locks([false; 3])?;
    }
    for (index, button) in BUTTONS[..5].iter().enumerate() {
        for pressed in [true, false] {
            let (action, checks) = if pressed {
                ("BUTTON_PRESS", &["Press", "Press input states"][..])
            } else {
                ("BUTTON_RELEASE", &["Release", "Release input states"][..])
            };
            injector.require_focus()?;
            client.observe(
                report,
                "Mouse",
                &format!("{button:?}"),
                checks,
                &format!("{action}\t{button:?}"),
                || injector.button(u16::try_from(index).map_err(|e| e.to_string())?, pressed),
            )?;
        }
    }
    client.observe(
        report,
        "Mouse",
        "Pointer",
        &["Movement", "Position"],
        "MOTION\t126\t104",
        || injector.move_to(126, 104),
    )?;
    for (name, x, y) in [
        ("Vertical +", 0, 1),
        ("Vertical -", 0, -1),
        ("Horizontal +", 1, 0),
        ("Horizontal -", -1, 0),
    ] {
        client.observe(
            report,
            "Mouse",
            "Scroll",
            &[name],
            &format!("SCROLL\t{x}\t{y}"),
            || injector.scroll(x, y),
        )?;
    }
    for character in ['a', 'é', '🦀'] {
        client.observe(
            report,
            "Text",
            &character.to_string(),
            &["Text and legacy modifiers"],
            &format!("TEXT\t{character}"),
            || injector.text(character),
        )?;
    }
    modifiers(report, client, injector)?;
    scenarios::locks(report, client, injector).map_err(|error| error.to_string())?;
    scenarios::batches(report, client, injector).map_err(|error| error.to_string())?;
    client.observe(
        report,
        "Mouse",
        "Boundary",
        &["Leave and hover"],
        "HOVER\tLEAVE",
        || injector.move_to(-20, 100),
    )?;
    client.observe(
        report,
        "Mouse",
        "Boundary",
        &["Enter and hover"],
        "HOVER\tENTER",
        || injector.move_to(120, 100),
    )?;
    scenarios::focus(report, client, injector).map_err(|error| error.to_string())
}

fn modifiers(
    report: &mut InputTestReport,
    client: &mut ClientProcess,
    injector: &mut Injector,
) -> Result<(), String> {
    for (key, mask) in [
        (Key::LeftShift, Modifiers::SHIFT),
        (Key::RightShift, Modifiers::SHIFT),
        (Key::LeftControl, Modifiers::CONTROL),
        (Key::RightControl, Modifiers::CONTROL),
        (Key::LeftAlt, Modifiers::ALT),
        (Key::RightAlt, Modifiers::ALT),
    ] {
        let name = format!("{key:?}");
        scenarios::key_action(
            report,
            client,
            injector,
            "Modifiers",
            &name,
            key,
            true,
            mask.bits(),
        )
        .map_err(|error| error.to_string())?;
        // Alt+A is a system shortcut; the bare Alt and modified mouse cases retain coverage.
        if mask == Modifiers::ALT {
            for check in ["Press", "Release"] {
                report.defer("Keyboard modifiers", &name, check,
                    "Alt+A system-key delivery and AltGr layout handling require a qualified native Windows profile");
            }
        } else {
            for down in [true, false] {
                scenarios::key_action(
                    report,
                    client,
                    injector,
                    "Keyboard modifiers",
                    &name,
                    Key::A,
                    down,
                    mask.bits(),
                )
                .map_err(|error| error.to_string())?;
            }
        }
        for down in [true, false] {
            scenarios::button_action(
                report,
                client,
                injector,
                "Mouse modifiers",
                &name,
                MouseButton::Left,
                down,
                mask.bits(),
            )
            .map_err(|error| error.to_string())?;
        }
        // GLFW reports the released modifier cleared on Win32, unlike X11's pre-event mask.
        scenarios::key_action(report, client, injector, "Modifiers", &name, key, false, 0)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

struct Injector {
    window: HWND,
    previous_focus: HWND,
    previous_cursor: POINT,
    layout: String,
    initial_locks: [bool; 3],
    locks: [bool; 3],
    held_keys: Vec<(u16, bool)>,
    held_buttons: Vec<u16>,
    held_text: Vec<u16>,
}

impl Injector {
    fn new() -> Result<Self, String> {
        // SAFETY: Key-state and layout queries take scalar codes; the current thread owns no
        // borrowed data. GetCursorPos receives a valid writable POINT for the duration of the call.
        unsafe {
            for code in 1..=254 {
                if GetAsyncKeyState(code) < 0 {
                    return Err(format!(
                        "native key/button 0x{code:x} is already held; release it before testing"
                    ));
                }
            }
            let mut cursor = POINT::default();
            if GetCursorPos(&raw mut cursor) == 0 {
                return Err(os_error("GetCursorPos"));
            }
            let initial_locks = LOCKS.map(|(vk, _)| GetKeyState(vk) & 1 != 0);
            Ok(Self {
                window: std::ptr::null_mut(),
                previous_focus: GetForegroundWindow(),
                previous_cursor: cursor,
                layout: format!("{:p}", GetKeyboardLayout(0)),
                initial_locks,
                locks: initial_locks,
                held_keys: Vec::new(),
                held_buttons: Vec::new(),
                held_text: Vec::new(),
            })
        }
    }

    fn attach(&mut self, title: &str, pid: u32) -> Result<(), String> {
        let title: Vec<_> = title.encode_utf16().chain(Some(0)).collect();
        // SAFETY: The title is NUL-terminated and live for FindWindowW. Window identity is
        // independently checked against the live child PID before any native input is sent.
        unsafe {
            let window = FindWindowW(std::ptr::null(), title.as_ptr());
            let mut actual_pid = 0;
            let thread = GetWindowThreadProcessId(window, &raw mut actual_pid);
            if window.is_null() || thread == 0 || actual_pid != pid {
                return Err(
                    "Win32 window/PID identity does not match the public input client".into(),
                );
            }
            self.window = window;
            self.layout = format!("{:p}", GetKeyboardLayout(thread));
            let _ = SetForegroundWindow(window);
        }
        Ok(())
    }

    fn require_focus(&self) -> Result<(), String> {
        // SAFETY: The OS returns an opaque handle; it is only compared with the identified client.
        if unsafe { GetForegroundWindow() } == self.window && !self.window.is_null() {
            Ok(())
        } else {
            Err("public Win32 client is no longer the foreground window; injection stopped".into())
        }
    }

    fn key(&mut self, code: u16, down: bool, pause: bool) -> Result<(), String> {
        win32_input::post(&json!({"kind":"key", "code":code, "down":down, "pause":pause}))?;
        if down && !self.held_keys.contains(&(code, pause)) {
            self.held_keys.push((code, pause));
            if !pause {
                if let Some(index) = LOCKS.iter().position(|(_, scan)| *scan == code) {
                    self.locks[index] = !self.locks[index];
                }
            }
        } else if !down {
            self.held_keys.retain(|held| *held != (code, pause));
        }
        Ok(())
    }

    fn button(&mut self, code: u16, down: bool) -> Result<(), String> {
        win32_input::post(&json!({"kind":"mouse", "code":code, "down":down}))?;
        if down && !self.held_buttons.contains(&code) {
            self.held_buttons.push(code);
        } else if !down {
            self.held_buttons.retain(|held| *held != code);
        }
        Ok(())
    }

    fn text(&mut self, character: char) -> Result<(), String> {
        let mut buffer = [0; 2];
        for code in character.encode_utf16(&mut buffer) {
            win32_input::post(&json!({"kind":"text", "code":code, "down":true}))?;
            self.held_text.push(*code);
            win32_input::post(&json!({"kind":"text", "code":code, "down":false}))?;
            self.held_text.retain(|held| *held != *code);
        }
        Ok(())
    }

    fn move_to(&self, x: i32, y: i32) -> Result<(), String> {
        let mut point = POINT { x, y };
        let mut rect = RECT::default();
        // SAFETY: The identified client HWND is live until ClientProcess is reaped; POINT and
        // RECT are writable stack values. No foreign window is modified or destroyed.
        unsafe {
            if self.window.is_null()
                || GetClientRect(self.window, &raw mut rect) == 0
                || rect.right < 160
                || rect.bottom < 140
            {
                return Err("native Win32 client geometry is unavailable or too small".into());
            }
            if ClientToScreen(self.window, &raw mut point) == 0
                || SetCursorPos(point.x, point.y) == 0
            {
                return Err(os_error("client pointer positioning"));
            }
        }
        Ok(())
    }

    fn scroll(&self, x: i32, y: i32) -> Result<(), String> {
        let delta = (if x == 0 { y } else { x }) * 120;
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: if x == 0 {
                        MOUSEEVENTF_WHEEL
                    } else {
                        MOUSEEVENTF_HWHEEL
                    },
                    mouseData: u32::from_ne_bytes(delta.to_ne_bytes()),
                    ..MOUSEINPUT::default()
                },
            },
        };
        let size = i32::try_from(std::mem::size_of::<INPUT>()).map_err(|e| e.to_string())?;
        // SAFETY: One initialized INPUT is live for the call with its exact ABI size. Signed
        // wheel data preserves its two's-complement bit pattern in Win32's unsigned field.
        if unsafe { SendInput(1, &raw const input, size) } == 1 {
            Ok(())
        } else {
            Err(os_error("SendInput wheel"))
        }
    }

    fn set_locks(&mut self, desired: [bool; 3]) -> Result<(), String> {
        for (index, (_, scan)) in LOCKS.into_iter().enumerate() {
            if self.locks[index] != desired[index] {
                self.key(scan, true, false)?;
                self.key(scan, false, false)?;
            }
        }
        Ok(())
    }

    fn restore(&mut self) -> Result<(), String> {
        let mut errors = Vec::new();
        for code in self.held_text.clone().into_iter().rev() {
            match win32_input::post(&json!({"kind":"text", "code":code, "down":false})) {
                Ok(()) => self.held_text.retain(|held| *held != code),
                Err(error) => errors.push(error),
            }
        }
        for code in self.held_buttons.clone().into_iter().rev() {
            if let Err(error) = self.button(code, false) {
                errors.push(error);
            }
        }
        for (code, pause) in self.held_keys.clone().into_iter().rev() {
            if let Err(error) = self.key(code, false, pause) {
                errors.push(error);
            }
        }
        if let Err(error) = self.set_locks(self.initial_locks) {
            errors.push(error);
        }
        // SAFETY: Restore only the saved cursor coordinates and pre-existing foreground HWND
        // after checking it is still a window. This never destroys an external window.
        unsafe {
            if SetCursorPos(self.previous_cursor.x, self.previous_cursor.y) == 0 {
                errors.push(os_error("restore pointer"));
            }
            if !self.previous_focus.is_null() && IsWindow(self.previous_focus) != 0 {
                let _ = SetForegroundWindow(self.previous_focus);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("Win32 input cleanup: {errors:?}"))
        }
    }
}

impl InputInjector for Injector {
    fn key_available(&self, key: Key) -> bool {
        KEYS.iter()
            .any(|fixture| fixture.key == key && fixture.code.is_some())
    }

    fn key(&mut self, key: Key, pressed: bool) -> Result<(), String> {
        let code = KEYS
            .iter()
            .find(|fixture| fixture.key == key)
            .and_then(|fixture| fixture.code)
            .ok_or("no Win32 physical key fixture")?;
        Injector::key(self, code, pressed, key == Key::Pause)
    }

    fn button(&mut self, button: MouseButton, pressed: bool) -> Result<(), String> {
        let index = BUTTONS
            .iter()
            .position(|named| *named == button)
            .ok_or("no Win32 physical mouse fixture")?;
        Injector::button(
            self,
            u16::try_from(index).map_err(|error| error.to_string())?,
            pressed,
        )
    }

    fn prepare_focus_pointer(&self) -> Result<(), String> {
        self.move_to(120, 100)
    }
    fn tap_delay(&self) -> Duration {
        Duration::ZERO
    }
}

impl Drop for Injector {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

fn os_error(operation: &str) -> String {
    format!("{operation}: {}", std::io::Error::last_os_error())
}
