// SPDX-FileCopyrightText: 2026 Naouel Bouhali
// SPDX-License-Identifier: MIT

//! Complete Windows qualification inventory, including explicitly unprepared native inputs.

use super::{common_input_scenarios as scenarios, native_input_report::InputTestReport};
use vmnl_graphics::{GamepadAxis, GamepadButton, JoystickId, Key, MouseButton};

#[path = "../../platform/src/input_key_table.rs"]
mod input_key_table;

#[cfg(test)]
#[path = "../../support/input_keys.rs"]
mod named_keys;

#[derive(Clone, Copy)]
pub(crate) struct KeyFixture {
    pub(crate) key: Key,
    pub(crate) code: Option<u16>,
}

const fn key_fixture(
    key: Key,
    _xkb: &str,
    _evdev: Option<u16>,
    code: Option<u16>,
    _cocoa: Option<u16>,
) -> KeyFixture {
    KeyFixture { key, code }
}

pub(crate) const KEYS: [KeyFixture; 120] = input_key_table::key_mappings!(key_fixture, Key);
pub(crate) const KEY_CHECKS: &[&str] = &[
    "Press",
    "Press input states",
    "Release",
    "Release input states",
    "Scancode",
];
pub(crate) const BUTTON_CHECKS: &[&str] = &[
    "Press",
    "Press input states",
    "Release",
    "Release input states",
];
// The same variant list generates the plan and an exhaustive match. Enum additions must
// update the native inventory even if a public COUNT constant was accidentally left unchanged.
macro_rules! finite_inventory {
    ($name:ident, $kind:ident, $count:expr; $($variant:ident),+ $(,)?) => {
        pub(crate) const $name: [$kind; $count] = [$($kind::$variant),+];
        #[cfg(test)]
        const _: fn($kind) = |value| match value { $($kind::$variant)|+ => () };
    };
}

finite_inventory!(BUTTONS, MouseButton, 8;
    Left, Right, Middle, Button4, Button5, Button6, Button7, Button8);
finite_inventory!(GAMEPAD_BUTTONS, GamepadButton, GamepadButton::COUNT;
    A, B, X, Y, LeftBumper, RightBumper, Back, Start, Guide, LeftThumb, RightThumb,
    DpadUp, DpadRight, DpadDown, DpadLeft);
finite_inventory!(GAMEPAD_AXES, GamepadAxis, GamepadAxis::COUNT;
    LeftX, LeftY, RightX, RightY, LeftTrigger, RightTrigger);
finite_inventory!(JOYSTICK_SLOTS, JoystickId, JoystickId::COUNT;
    Joystick1, Joystick2, Joystick3, Joystick4, Joystick5, Joystick6, Joystick7,
    Joystick8, Joystick9, Joystick10, Joystick11, Joystick12, Joystick13,
    Joystick14, Joystick15, Joystick16);
pub(crate) fn plan() -> InputTestReport {
    let mut report = InputTestReport::default();
    report.plan(
        "Environment",
        "Win32 / Vulkan / SendInput",
        &["Readiness", "Input and lock restoration", "Client shutdown"],
    );
    pending(
        &mut report,
        "Environment",
        "Selected Vulkan device",
        &["Device and driver"],
        "loader diagnostics do not establish the public client's selected physical device/driver",
    );
    for fixture in KEYS {
        let name = format!("{:?}", fixture.key);
        report.plan("Keyboard", &name, KEY_CHECKS);
        if fixture.code.is_none() {
            for check in KEY_CHECKS {
                report.exclude("Keyboard", &name, check,
                    "GLFW 3.4 Win32 key table has no scancode mapping for this named key (World1/F25)");
            }
        } else if matches!(fixture.key, Key::LeftSuper | Key::RightSuper) {
            for check in KEY_CHECKS {
                report.defer("Keyboard", &name, check,
                    "bare Windows-key release opens Start; a public-window fixture retaining focus is not qualified");
            }
        } else if fixture.key == Key::PrintScreen {
            for check in KEY_CHECKS {
                report.defer("Keyboard", &name, check,
                    "GLFW Win32 synthesizes a press/release pair for VK_SNAPSHOT; an independent paired-event public oracle is still required");
            }
        }
    }
    report.plan("Keyboard", "Unknown", &["Press", "Release", "Scancode"]);
    for check in ["Press", "Release", "Scancode"] {
        report.defer("Keyboard", "Unknown", check,
            "no independently specified native unknown-key fixture; deterministic Unknown coverage remains separate");
    }
    for (index, button) in BUTTONS.into_iter().enumerate() {
        let name = format!("{button:?}");
        report.plan("Mouse", &name, BUTTON_CHECKS);
        if index >= 5 {
            for check in BUTTON_CHECKS {
                report.exclude("Mouse", &name, check,
                    "GLFW 3.4 Win32 handles left/right/middle/XBUTTON1/XBUTTON2 only; buttons 6–8 have no native backend mapping");
            }
        }
    }
    report.plan("Mouse", "Pointer", &["Movement", "Position"]);
    report.plan(
        "Mouse",
        "Scroll",
        &["Vertical +", "Vertical -", "Horizontal +", "Horizontal -"],
    );
    report.plan("Mouse", "Boundary", &["Leave and hover", "Enter and hover"]);
    for character in ['a', 'é', '🦀'] {
        report.plan(
            "Text",
            &character.to_string(),
            &["Text and legacy modifiers"],
        );
    }
    scenarios::plan_batches(&mut report);
    for key in [
        Key::LeftShift,
        Key::RightShift,
        Key::LeftControl,
        Key::RightControl,
        Key::LeftAlt,
        Key::RightAlt,
    ] {
        report.plan("Modifiers", &format!("{key:?}"), &["Press", "Release"]);
        report.plan(
            "Keyboard modifiers",
            &format!("{key:?}"),
            &["Press", "Release"],
        );
        report.plan(
            "Mouse modifiers",
            &format!("{key:?}"),
            &["Press", "Release"],
        );
    }
    scenarios::plan_locks(&mut report);
    scenarios::plan_focus(&mut report);
    pending(&mut report, "Keyboard", "A repeat", &["Native repeat and snapshots"],
        "SendInput key-down does not start hardware auto-repeat; explicit repeated injection would not prove held-key repeat");
    for mode in ["Normal", "Hidden", "Disabled", "Captured", "Raw motion"] {
        pending(
            &mut report,
            "Cursor",
            mode,
            &["Capability and behavior"],
            "public Win32 cursor-mode/raw-motion scenario is not prepared",
        );
    }
    for button in GAMEPAD_BUTTONS {
        pending(
            &mut report,
            "Gamepad buttons",
            &format!("{button:?}"),
            &["Press", "Release"],
            JOYSTICK_BLOCKER,
        );
    }
    for axis in GAMEPAD_AXES {
        pending(
            &mut report,
            "Gamepad axes",
            &format!("{axis:?}"),
            &["Minimum", "Neutral", "Maximum", "Intermediate"],
            JOYSTICK_BLOCKER,
        );
    }
    for hat in [
        "CENTERED",
        "UP",
        "RIGHT",
        "DOWN",
        "LEFT",
        "RIGHT_UP",
        "RIGHT_DOWN",
        "LEFT_UP",
        "LEFT_DOWN",
    ] {
        pending(
            &mut report,
            "Joystick hats",
            hat,
            &["Observation"],
            JOYSTICK_BLOCKER,
        );
    }
    for slot in JOYSTICK_SLOTS {
        pending(
            &mut report,
            "Joystick slots",
            &format!("{slot:?}"),
            &["Scan and identity"],
            JOYSTICK_BLOCKER,
        );
    }
    for input in [
        "Declared raw button indices",
        "Declared raw axis indices",
        "Declared raw hat indices",
        "Mapping replacement/loss/restoration",
        "Held disconnect and reconnect",
        "Runtime/window consumer isolation",
        "Callback cleanup",
        "Left/right stick configurations and dead zones",
    ] {
        pending(
            &mut report,
            "Joystick scenarios",
            input,
            &["Observation"],
            JOYSTICK_BLOCKER,
        );
    }
    report
}

const JOYSTICK_BLOCKER: &str = "Windows virtual HID supplier/version/descriptor and owned-device lifecycle are not selected; VHF needs a separately provisioned kernel driver";

fn pending(
    report: &mut InputTestReport,
    section: &str,
    input: &str,
    checks: &[&str],
    reason: &str,
) {
    report.plan(section, input, checks);
    for check in checks {
        report.defer(section, input, check, reason);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_plan_preserves_every_named_key_and_does_not_qualify_missing_fixtures() {
        let keys: std::collections::HashSet<_> = KEYS.iter().map(|fixture| fixture.key).collect();
        assert_eq!(keys.len(), 120);
        for key in named_keys::KEYS {
            assert!(keys.contains(&key) && named_keys::is_named_key(key));
        }
        assert!(!named_keys::is_named_key(Key::Unknown));
        let report = plan();
        assert!(!report.is_complete());
        let value = report.json("win32-input");
        assert_eq!(value["qualified"], false);
        let checks = value["checks"].as_array().expect("check array");
        assert_eq!(
            checks.iter().filter(|c| c["section"] == "Keyboard").count(),
            603 + 1
        );
        assert_eq!(
            checks
                .iter()
                .filter(|c| c["section"] == "Mouse"
                    && BUTTON_CHECKS.contains(&c["check"].as_str().unwrap_or("")))
                .count(),
            32
        );
        for (section, count) in [
            ("Gamepad buttons", 30),
            ("Gamepad axes", 24),
            ("Joystick hats", 9),
            ("Joystick slots", 16),
        ] {
            let rows: Vec<_> = checks.iter().filter(|c| c["section"] == section).collect();
            assert_eq!(rows.len(), count);
            assert!(rows
                .iter()
                .all(|c| c["status"] == "NOT RUN"
                    && c["reason"].as_str().is_some_and(|s| !s.is_empty())));
        }
        for name in ["LeftSuper", "RightSuper", "Unknown", "PrintScreen"] {
            assert!(checks
                .iter()
                .filter(|c| c["section"] == "Keyboard" && c["input"] == name)
                .all(|c| c["status"] == "NOT RUN"));
        }
        for input in [
            "Declared raw button indices",
            "Declared raw axis indices",
            "Declared raw hat indices",
        ] {
            assert!(checks.iter().any(|c| c["section"] == "Joystick scenarios"
                && c["input"] == input
                && c["status"] == "NOT RUN"));
        }
        assert_eq!(value["totals"]["excluded"], 22);
    }
}
