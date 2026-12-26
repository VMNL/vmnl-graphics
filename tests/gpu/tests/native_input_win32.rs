// SPDX-FileCopyrightText: 2026 Naouel Bouhali
// SPDX-License-Identifier: MIT

//! Opt-in Win32 public input driver and headless qualification-plan regressions.

#[path = "../src/common_input_scenarios.rs"]
mod common_input_scenarios;
#[path = "../../support/input_process.rs"]
mod native_input_process;
#[path = "../../support/input_report.rs"]
mod native_input_report;
#[path = "../../platform/src/win32_input.rs"]
mod win32_input;
#[path = "../src/win32_input_plan.rs"]
mod win32_input_plan;

#[cfg(target_os = "windows")]
#[path = "../src/win32_input_driver.rs"]
mod win32_input_driver;

#[cfg(target_os = "windows")]
#[test]
#[ignore = "requires a native interactive Windows desktop and Vulkan; injects keyboard/mouse input"]
fn vmnl_public_native_windows_keyboard_and_mouse() -> Result<(), String> {
    win32_input_driver::run()
}
