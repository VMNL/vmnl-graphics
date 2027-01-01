// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-FileCopyrightText: 2026 Naouel Bouhali
// SPDX-License-Identifier: MIT

//! Shared public input scenarios; native injection and pacing belong to each OS adapter.

use super::native_input_process::ClientProcess;
use super::native_input_report::InputTestReport;
use std::{thread, time::Duration};
use vmnl_graphics::{Key, Modifiers, MouseButton, VMNLError, VMNLErrorKind, VMNLResult};

pub(super) trait InputInjector {
    fn key_available(&self, key: Key) -> bool;
    fn key(&mut self, key: Key, pressed: bool) -> Result<(), String>;
    fn button(&mut self, button: MouseButton, pressed: bool) -> Result<(), String>;
    fn prepare_focus_pointer(&self) -> Result<(), String>;
    // X11 separates timestamps for XIM; SendInput does not need this inter-tap delay.
    fn tap_delay(&self) -> Duration;
}

pub(super) const BATCHES: &[(&str, &[&str])] = &[
    (
        "tap",
        &[
            "Same poll press/release",
            "Non-consuming queries",
            "Next empty poll",
        ],
    ),
    (
        "held",
        &[
            "Press",
            "Non-consuming held queries",
            "Empty poll preserves hold",
            "Release",
        ],
    ),
    ("clear", &["Press", "Clear preserves hold", "Release"]),
    (
        "disabled",
        &[
            "Disabled press snapshot",
            "Disabled release snapshot",
            "Delivery restored",
            "Press",
            "Release",
        ],
    ),
];

pub(super) fn plan_batches(report: &mut InputTestReport) {
    for label in ["Key", "Button"] {
        for (suffix, checks) in BATCHES {
            report.plan("Batches", &format!("{label} {suffix}"), checks);
        }
    }
}

pub(super) fn plan_locks(report: &mut InputTestReport) {
    report.plan("Locks", "Reporting enabled", &["Reporting mode"]);
    report.plan("Locks", "Reporting disabled", &["Reporting mode"]);
    for key in [Key::CapsLock, Key::NumLock] {
        for phase in 1..=2 {
            for target in ["toggle", "key", "button"] {
                report.plan(
                    "Locks",
                    &format!("{key:?} phase {phase} / {target}"),
                    &["Press", "Release"],
                );
            }
        }
    }
}

pub(super) fn plan_focus(report: &mut InputTestReport) {
    report.plan("Focus", "Held A", &["Press"]);
    report.plan("Focus", "Held left", &["Press"]);
    report.plan(
        "Focus",
        "Cycle",
        &[
            "Receiver prepared",
            "Receiver ready",
            "Focus loss and synthetic releases",
            "Focus restored after cleanup",
        ],
    );
}

pub(super) fn prepare_focus(
    report: &mut InputTestReport,
    client: &mut ClientProcess,
    injector: &impl InputInjector,
) -> VMNLResult<()> {
    client
        .observe(
            report,
            "Focus",
            "Cycle",
            &["Receiver prepared"],
            "PREPARE_FOCUS",
            || Ok(()),
        )
        .map_err(invalid_state)?;
    client
        .observe(
            report,
            "Focus",
            "Cycle",
            &["Receiver ready"],
            "FOCUS_READY",
            || injector.prepare_focus_pointer(),
        )
        .map_err(invalid_state)?;
    Ok(())
}

pub(super) fn focus(
    report: &mut InputTestReport,
    client: &mut ClientProcess,
    injector: &mut impl InputInjector,
) -> VMNLResult<()> {
    if injector.key_available(Key::A) {
        prepare_focus(report, client, injector)?;
        key_action(report, client, injector, "Focus", "Held A", Key::A, true, 0)?;
        button_action(
            report,
            client,
            injector,
            "Focus",
            "Held left",
            MouseButton::Left,
            true,
            0,
        )?;
        client
            .observe(
                report,
                "Focus",
                "Cycle",
                &["Focus loss and synthetic releases"],
                "FOCUS_LOSS",
                || Ok(()),
            )
            .map_err(invalid_state)?;
        // Freeze synthetic-release evidence before physical cleanup can generate new callbacks.
        client
            .observe(
                report,
                "Focus",
                "Cycle",
                &["Focus restored after cleanup"],
                "RESTORE_FOCUS",
                || {
                    injector.button(MouseButton::Left, false)?;
                    injector.key(Key::A, false)
                },
            )
            .map_err(invalid_state)?;
    } else {
        exclude(
            report,
            "Focus",
            "Held A",
            &["Press"],
            "physical A fixture is unavailable",
        );
        exclude(
            report,
            "Focus",
            "Held left",
            &["Press"],
            "physical A fixture is unavailable",
        );
        exclude(
            report,
            "Focus",
            "Cycle",
            &[
                "Receiver prepared",
                "Receiver ready",
                "Focus loss and synthetic releases",
                "Focus restored after cleanup",
            ],
            "physical A fixture is unavailable",
        );
    }
    Ok(())
}

pub(super) fn locks(
    report: &mut InputTestReport,
    client: &mut ClientProcess,
    injector: &mut impl InputInjector,
) -> VMNLResult<()> {
    client
        .observe(
            report,
            "Locks",
            "Reporting enabled",
            &["Reporting mode"],
            "LOCK_REPORTING\tON",
            || Ok(()),
        )
        .map_err(invalid_state)?;
    for (key, mask) in [
        (Key::CapsLock, Modifiers::CAPS_LOCK),
        (Key::NumLock, Modifiers::NUM_LOCK),
    ] {
        if !injector.key_available(key) || !injector.key_available(Key::A) {
            for phase in 1..=2 {
                for target in ["toggle", "key", "button"] {
                    exclude(
                        report,
                        "Locks",
                        &format!("{key:?} phase {phase} / {target}"),
                        &["Press", "Release"],
                        "required physical lock/A fixture is absent",
                    );
                }
            }
            continue;
        }
        for phase in 1..=2 {
            let mask = if phase == 1 { mask.bits() } else { 0 };
            let name = format!("{key:?} phase {phase}");
            for (target, subject) in [("toggle", key), ("key", Key::A)] {
                for pressed in [true, false] {
                    key_action(
                        report,
                        client,
                        injector,
                        "Locks",
                        &format!("{name} / {target}"),
                        subject,
                        pressed,
                        mask,
                    )?;
                }
            }
            for pressed in [true, false] {
                button_action(
                    report,
                    client,
                    injector,
                    "Locks",
                    &format!("{name} / button"),
                    MouseButton::Left,
                    pressed,
                    mask,
                )?;
            }
            // Distinct native timestamps avoid XIM's duplicate key-press filter.
            thread::sleep(injector.tap_delay());
        }
    }
    client
        .observe(
            report,
            "Locks",
            "Reporting disabled",
            &["Reporting mode"],
            "LOCK_REPORTING\tOFF",
            || Ok(()),
        )
        .map_err(invalid_state)
}

pub(super) fn batches(
    report: &mut InputTestReport,
    client: &mut ClientProcess,
    injector: &mut impl InputInjector,
) -> VMNLResult<()> {
    for (keyboard, label, device) in [(true, "Key", "KEY"), (false, "Button", "BUTTON")] {
        if keyboard && !injector.key_available(Key::A) {
            for (suffix, checks) in BATCHES {
                exclude(
                    report,
                    "Batches",
                    &format!("{label} {suffix}"),
                    checks,
                    "physical A fixture is unavailable",
                );
            }
            continue;
        }
        client
            .observe(
                report,
                "Batches",
                &format!("{label} tap"),
                &[
                    "Same poll press/release",
                    "Non-consuming queries",
                    "Next empty poll",
                ],
                &format!("TAP_BATCH\t{device}"),
                || {
                    native_action(injector, keyboard, true)?;
                    thread::sleep(injector.tap_delay());
                    native_action(injector, keyboard, false)?;
                    // Both checked OS requests precede the INJECTED barrier and the client's single poll.
                    thread::sleep(Duration::from_millis(100));
                    Ok(())
                },
            )
            .map_err(invalid_state)?;
        for (suffix, action, checks) in [
            (
                "held",
                "EMPTY_HELD",
                &["Non-consuming held queries", "Empty poll preserves hold"][..],
            ),
            ("clear", "CLEAR_HELD", &["Clear preserves hold"][..]),
        ] {
            let name = format!("{label} {suffix}");
            device_action(report, client, injector, &name, keyboard, true)?;
            client
                .observe(
                    report,
                    "Batches",
                    &name,
                    checks,
                    &format!("{action}\t{device}"),
                    || Ok(()),
                )
                .map_err(invalid_state)?;
            device_action(report, client, injector, &name, keyboard, false)?;
        }
        let name = format!("{label} disabled");
        for pressed in [true, false] {
            let (action, check) = if pressed {
                ("DISABLED_PRESS", "Disabled press snapshot")
            } else {
                ("DISABLED_RELEASE", "Disabled release snapshot")
            };
            client
                .observe(
                    report,
                    "Batches",
                    &name,
                    &[check],
                    &format!("{action}\t{device}"),
                    || native_action(injector, keyboard, pressed),
                )
                .map_err(invalid_state)?;
        }
        client
            .observe(
                report,
                "Batches",
                &name,
                &["Delivery restored"],
                &format!("RESTORE_DELIVERY\t{device}"),
                || Ok(()),
            )
            .map_err(invalid_state)?;
        device_action(report, client, injector, &name, keyboard, true)?;
        device_action(report, client, injector, &name, keyboard, false)?;
    }
    Ok(())
}

fn native_action(
    injector: &mut impl InputInjector,
    keyboard: bool,
    pressed: bool,
) -> Result<(), String> {
    if keyboard {
        injector.key(Key::A, pressed)
    } else {
        injector.button(MouseButton::Left, pressed)
    }
}

fn device_action(
    report: &mut InputTestReport,
    client: &mut ClientProcess,
    injector: &mut impl InputInjector,
    name: &str,
    keyboard: bool,
    pressed: bool,
) -> VMNLResult<()> {
    if keyboard {
        key_action(
            report,
            client,
            injector,
            "Batches",
            name,
            Key::A,
            pressed,
            0,
        )
    } else {
        button_action(
            report,
            client,
            injector,
            "Batches",
            name,
            MouseButton::Left,
            pressed,
            0,
        )
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn key_action(
    report: &mut InputTestReport,
    client: &mut ClientProcess,
    injector: &mut impl InputInjector,
    section: &str,
    name: &str,
    key: Key,
    pressed: bool,
    mask: u8,
) -> VMNLResult<()> {
    let (action, check) = if pressed {
        ("MOD_KEY_PRESS", "Press")
    } else {
        ("MOD_KEY_RELEASE", "Release")
    };
    client
        .observe(
            report,
            section,
            name,
            &[check],
            &format!("{action}\t{key:?}\t{mask}"),
            || injector.key(key, pressed),
        )
        .map_err(invalid_state)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn button_action(
    report: &mut InputTestReport,
    client: &mut ClientProcess,
    injector: &mut impl InputInjector,
    section: &str,
    name: &str,
    button: MouseButton,
    pressed: bool,
    mask: u8,
) -> VMNLResult<()> {
    let (action, check) = if pressed {
        ("MOD_BUTTON_PRESS", "Press")
    } else {
        ("MOD_BUTTON_RELEASE", "Release")
    };
    client
        .observe(
            report,
            section,
            name,
            &[check],
            &format!("{action}\t{button:?}\t{mask}"),
            || injector.button(button, pressed),
        )
        .map_err(invalid_state)
}

pub(super) fn exclude(
    report: &mut InputTestReport,
    section: &str,
    name: &str,
    checks: &[&str],
    reason: &str,
) {
    for check in checks {
        report.exclude(section, name, check, reason);
    }
}

fn invalid_state(message: impl Into<String>) -> VMNLError {
    VMNLError::new(VMNLErrorKind::InvalidState(message.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, process::Command};

    #[derive(Default)]
    struct Recorder {
        actions: RefCell<Vec<String>>,
        missing: Option<Key>,
    }

    impl InputInjector for Recorder {
        fn key_available(&self, key: Key) -> bool {
            self.missing != Some(key)
        }
        fn key(&mut self, key: Key, pressed: bool) -> Result<(), String> {
            assert!(self.key_available(key));
            self.actions.borrow_mut().push(format!("{key:?} {pressed}"));
            Ok(())
        }
        fn button(&mut self, button: MouseButton, pressed: bool) -> Result<(), String> {
            self.actions
                .borrow_mut()
                .push(format!("{button:?} {pressed}"));
            Ok(())
        }
        fn prepare_focus_pointer(&self) -> Result<(), String> {
            self.actions.borrow_mut().push("prepare focus".into());
            Ok(())
        }
        fn tap_delay(&self) -> Duration {
            Duration::ZERO
        }
    }

    type Step = (String, Vec<&'static str>);

    fn step(action: impl Into<String>, checks: &[&'static str]) -> Step {
        (action.into(), checks.to_vec())
    }

    fn client(steps: &[Step], fail: &str) -> ClientProcess {
        // An independent script checks every exact ARM action and responds through the real
        // bounded transport. It models protocol acknowledgements, never native input or VMNL.
        let script = r#"import json, sys
sys.stdout.reconfigure(newline='\n')
for number, (action, checks) in enumerate(json.loads(sys.argv[1]), 1):
    assert input() == f'ARM\t{number}\t{action}'
    print(f'READY\t{number}', flush=True)
    assert input() == f'INJECTED\t{number}'
    if action == sys.argv[2]:
        print(f'FAIL\t{number}\t{checks[0]}\tfixture rejected observation', flush=True)
        raise SystemExit(17)
    for check in checks:
        print(f'PASS\t{number}\t{check}', flush=True)
    print(f'OBSERVED\t{number}', flush=True)
assert input() == 'FINISH'
print('DONE', flush=True)
"#;
        let spec = serde_json::to_string(steps).expect("fixture serializes");
        ClientProcess::spawn(Command::new("python3").args(["-c", script, &spec, fail]))
            .expect("protocol fixture starts")
    }

    #[test]
    fn locks_keep_explicit_masks_action_order_and_missing_fixture_exclusions() {
        for missing_caps in [false, true] {
            let mut steps = vec![step("LOCK_REPORTING\tON", &["Reporting mode"])];
            let mut expected = Vec::new();
            // Literal public masks are independent of the scenario's flag construction.
            for (key, enabled_mask) in [("CapsLock", 16), ("NumLock", 32)] {
                if missing_caps && key == "CapsLock" {
                    continue;
                }
                for mask in [enabled_mask, 0] {
                    for subject in [key, "A"] {
                        for (action, pressed) in [("PRESS", true), ("RELEASE", false)] {
                            steps.push(step(
                                format!("MOD_KEY_{action}\t{subject}\t{mask}"),
                                &[if pressed { "Press" } else { "Release" }],
                            ));
                            expected.push(format!("{subject} {pressed}"));
                        }
                    }
                    for (action, pressed) in [("PRESS", true), ("RELEASE", false)] {
                        steps.push(step(
                            format!("MOD_BUTTON_{action}\tLeft\t{mask}"),
                            &[if pressed { "Press" } else { "Release" }],
                        ));
                        expected.push(format!("Left {pressed}"));
                    }
                }
            }
            steps.push(step("LOCK_REPORTING\tOFF", &["Reporting mode"]));
            let mut process = client(&steps, "");
            let mut report = InputTestReport::default();
            plan_locks(&mut report);
            let mut injector = Recorder {
                missing: missing_caps.then_some(Key::CapsLock),
                ..Recorder::default()
            };
            locks(&mut report, &mut process, &mut injector).expect("lock sequence succeeds");
            process
                .finish(Duration::from_secs(5))
                .expect("fixture exits");
            assert_eq!(*injector.actions.borrow(), expected);
            assert!(report.is_complete());
            let value = report.json("locks");
            assert_eq!(value["totals"]["checks"], 26);
            assert_eq!(
                value["totals"]["excluded"],
                if missing_caps { 12 } else { 0 }
            );
        }
    }

    #[test]
    fn batches_keep_poll_controls_and_native_pairs_without_inventing_missing_keys() {
        for missing_a in [false, true] {
            let mut steps = Vec::new();
            let mut expected = Vec::new();
            for (device, action_prefix, input) in
                [("KEY", "MOD_KEY", "A"), ("BUTTON", "MOD_BUTTON", "Left")]
            {
                if missing_a && device == "KEY" {
                    continue;
                }
                let press = format!("{action_prefix}_PRESS\t{input}\t0");
                let release = format!("{action_prefix}_RELEASE\t{input}\t0");
                steps.extend([
                    step(
                        format!("TAP_BATCH\t{device}"),
                        &[
                            "Same poll press/release",
                            "Non-consuming queries",
                            "Next empty poll",
                        ],
                    ),
                    step(&press, &["Press"]),
                    step(
                        format!("EMPTY_HELD\t{device}"),
                        &["Non-consuming held queries", "Empty poll preserves hold"],
                    ),
                    step(&release, &["Release"]),
                    step(&press, &["Press"]),
                    step(format!("CLEAR_HELD\t{device}"), &["Clear preserves hold"]),
                    step(&release, &["Release"]),
                    step(
                        format!("DISABLED_PRESS\t{device}"),
                        &["Disabled press snapshot"],
                    ),
                    step(
                        format!("DISABLED_RELEASE\t{device}"),
                        &["Disabled release snapshot"],
                    ),
                    step(
                        format!("RESTORE_DELIVERY\t{device}"),
                        &["Delivery restored"],
                    ),
                    step(&press, &["Press"]),
                    step(&release, &["Release"]),
                ]);
                for _ in 0..5 {
                    expected.extend([format!("{input} true"), format!("{input} false")]);
                }
            }
            let mut process = client(&steps, "");
            let mut report = InputTestReport::default();
            plan_batches(&mut report);
            let mut injector = Recorder {
                missing: missing_a.then_some(Key::A),
                ..Recorder::default()
            };
            batches(&mut report, &mut process, &mut injector).expect("batch sequence succeeds");
            process
                .finish(Duration::from_secs(5))
                .expect("fixture exits");
            assert_eq!(*injector.actions.borrow(), expected);
            assert!(report.is_complete());
            assert_eq!(
                report.json("batches")["totals"]["excluded"],
                if missing_a { 15 } else { 0 }
            );
        }
    }

    #[test]
    fn focus_release_injection_requires_acknowledged_synthetic_releases() {
        let steps = [
            step("PREPARE_FOCUS", &["Receiver prepared"]),
            step("FOCUS_READY", &["Receiver ready"]),
            step("MOD_KEY_PRESS\tA\t0", &["Press"]),
            step("MOD_BUTTON_PRESS\tLeft\t0", &["Press"]),
            step("FOCUS_LOSS", &["Focus loss and synthetic releases"]),
            step("RESTORE_FOCUS", &["Focus restored after cleanup"]),
        ];
        for rejected in [false, true] {
            let mut process = client(&steps, if rejected { "FOCUS_LOSS" } else { "" });
            let mut report = InputTestReport::default();
            plan_focus(&mut report);
            let mut injector = Recorder::default();
            let result = focus(&mut report, &mut process, &mut injector);
            let mut expected = vec!["prepare focus", "A true", "Left true"];
            if rejected {
                assert!(result.is_err());
                assert!(!report.is_complete());
                assert!(report.render().contains("FAIL"));
                assert!(report
                    .render()
                    .contains("Focus restored after cleanup: NOT RUN"));
            } else {
                result.expect("focus sequence succeeds");
                process
                    .finish(Duration::from_secs(5))
                    .expect("fixture exits");
                expected.extend(["Left false", "A false"]);
                assert!(report.is_complete());
            }
            assert_eq!(*injector.actions.borrow(), expected);
        }
    }
}
