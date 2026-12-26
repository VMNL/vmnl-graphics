// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Independent OS fixtures and ordered driver operations for public VMNL scenarios.

pub(super) use super::common_input_scenarios::prepare_focus;
use super::common_input_scenarios::{
    self as scenarios, batches, button_action, exclude, focus, key_action, locks,
};
use super::{invalid_state, ClientProcess, InputTestReport, X11Injector};
use std::{thread, time::Duration};
use vmnl_graphics::{Key, Modifiers, MouseButton, VMNLResult};

struct ModifierCase {
    name: String,
    keys: Vec<Key>,
    mask: u8,
}

const LEFT_MODIFIERS: [(Key, Modifiers); 4] = [
    (Key::LeftShift, Modifiers::SHIFT),
    (Key::LeftControl, Modifiers::CONTROL),
    (Key::LeftAlt, Modifiers::ALT),
    (Key::LeftSuper, Modifiers::SUPER),
];

fn modifier_cases() -> Vec<ModifierCase> {
    let mut cases = Vec::new();
    for subset in 1..16 {
        let selected: Vec<_> = LEFT_MODIFIERS
            .iter()
            .enumerate()
            .filter(|(index, _)| subset & (1 << index) != 0)
            .map(|(_, pair)| *pair)
            .collect();
        cases.push(ModifierCase {
            name: selected
                .iter()
                .map(|(key, _)| format!("{key:?}"))
                .collect::<Vec<_>>()
                .join("+"),
            keys: selected.iter().map(|(key, _)| *key).collect(),
            mask: selected
                .iter()
                .fold(0, |bits, (_, mask)| bits | mask.bits()),
        });
    }
    for (key, mask) in [
        (Key::RightShift, Modifiers::SHIFT),
        (Key::RightControl, Modifiers::CONTROL),
        (Key::RightAlt, Modifiers::ALT),
        (Key::RightSuper, Modifiers::SUPER),
    ] {
        cases.push(ModifierCase {
            name: format!("{key:?}"),
            keys: vec![key],
            mask: mask.bits(),
        });
    }
    cases
}

fn mouse_target(mask: u8) -> (u8, MouseButton) {
    // Alt/Super left clicks are grabbed by the qualified Linux window-manager profiles.
    if mask & (Modifiers::ALT | Modifiers::SUPER).bits() != 0 {
        (8, MouseButton::Button4)
    } else {
        (1, MouseButton::Left)
    }
}

fn key_target(mask: u8) -> bool {
    mask & (Modifiers::ALT | Modifiers::SUPER).bits() == 0
}

fn bit(key: Key) -> u8 {
    match key {
        Key::LeftShift | Key::RightShift => Modifiers::SHIFT.bits(),
        Key::LeftControl | Key::RightControl => Modifiers::CONTROL.bits(),
        Key::LeftAlt | Key::RightAlt => Modifiers::ALT.bits(),
        Key::LeftSuper | Key::RightSuper => Modifiers::SUPER.bits(),
        _ => 0,
    }
}

pub(super) fn plan(report: &mut InputTestReport) {
    report.plan(
        "Environment",
        "Extended fixtures",
        &["Unlocked modifiers", "Lock restoration"],
    );
    for case in modifier_cases() {
        for key in &case.keys {
            report.plan(
                "Modifiers",
                &format!("{} / {key:?}", case.name),
                &["Press", "Release"],
            );
        }
        if key_target(case.mask) {
            report.plan("Keyboard modifiers", &case.name, &["Press", "Release"]);
        }
        report.plan("Mouse modifiers", &case.name, &["Press", "Release"]);
    }
    for character in ['a', 'é', '🦀'] {
        report.plan(
            "Text",
            &character.to_string(),
            &["Text and legacy modifiers"],
        );
    }
    report.plan(
        "Keyboard",
        "A repeat",
        &["Press", "Native repeat and snapshots", "Release"],
    );
    scenarios::plan_batches(report);
    report.plan("Mouse", "Boundary", &["Leave and hover", "Enter and hover"]);
    scenarios::plan_locks(report);
    scenarios::plan_focus(report);
}

pub(super) fn run(
    report: &mut InputTestReport,
    client: &mut ClientProcess,
    injector: &mut X11Injector,
) -> VMNLResult<()> {
    report.run(
        "Environment",
        "Extended fixtures",
        "Unlocked modifiers",
        || injector.set_locks(0u8.into()).map_err(invalid_state),
    )?;
    for case in modifier_cases() {
        let missing = case.keys.iter().any(|key| injector.keycode(*key).is_none())
            || (key_target(case.mask) && injector.keycode(Key::A).is_none());
        if missing {
            for key in &case.keys {
                exclude(
                    report,
                    "Modifiers",
                    &format!("{} / {key:?}", case.name),
                    &["Press", "Release"],
                    "required physical modifier/A fixture is absent from active XKB map",
                );
            }
            if key_target(case.mask) {
                exclude(
                    report,
                    "Keyboard modifiers",
                    &case.name,
                    &["Press", "Release"],
                    "required physical modifier/A fixture is absent from active XKB map",
                );
            }
            exclude(
                report,
                "Mouse modifiers",
                &case.name,
                &["Press", "Release"],
                "required physical modifier fixture is absent from active XKB map",
            );
            continue;
        }
        let mut held = 0;
        for key in &case.keys {
            held |= bit(*key);
            key_action(
                report,
                client,
                injector,
                "Modifiers",
                &format!("{} / {key:?}", case.name),
                *key,
                true,
                held,
            )?;
        }
        if key_target(case.mask) {
            key_action(
                report,
                client,
                injector,
                "Keyboard modifiers",
                &case.name,
                Key::A,
                true,
                held,
            )?;
            key_action(
                report,
                client,
                injector,
                "Keyboard modifiers",
                &case.name,
                Key::A,
                false,
                held,
            )?;
        }
        let (server_button, button) = mouse_target(case.mask);
        if server_button <= injector.maximum_server_button {
            button_action(
                report,
                client,
                injector,
                "Mouse modifiers",
                &case.name,
                button,
                true,
                held,
            )?;
            button_action(
                report,
                client,
                injector,
                "Mouse modifiers",
                &case.name,
                button,
                false,
                held,
            )?;
        } else {
            exclude(
                report,
                "Mouse modifiers",
                &case.name,
                &["Press", "Release"],
                "modified side button exceeds active X11 pointer mapping limit",
            );
        }
        for key in case.keys.iter().rev() {
            key_action(
                report,
                client,
                injector,
                "Modifiers",
                &format!("{} / {key:?}", case.name),
                *key,
                false,
                held,
            )?;
            held &= !bit(*key);
        }
    }
    locks(report, client, injector)?;
    for (character, code) in injector.text_keys.clone() {
        let name = character.to_string();
        if let Some(code) = code {
            client
                .observe(
                    report,
                    "Text",
                    &name,
                    &["Text and legacy modifiers"],
                    &format!("TEXT\t{character}"),
                    || {
                        injector.press_key(code)?;
                        thread::sleep(Duration::from_millis(30));
                        injector.release_key(code)
                    },
                )
                .map_err(invalid_state)?;
        } else {
            exclude(report, "Text", &name, &["Text and legacy modifiers"], "scalar has no unmodified group-1/level-1 keysym in the active group-0 XKB map; no layout or input method is changed");
        }
    }
    if let Some(reason) = &injector.repeat_exclusion {
        exclude(
            report,
            "Keyboard",
            "A repeat",
            &["Press", "Native repeat and snapshots", "Release"],
            reason,
        );
    } else {
        key_action(
            report,
            client,
            injector,
            "Keyboard",
            "A repeat",
            Key::A,
            true,
            0,
        )?;
        client
            .observe(
                report,
                "Keyboard",
                "A repeat",
                &["Native repeat and snapshots"],
                "REPEAT",
                || Ok(()),
            )
            .map_err(invalid_state)?;
        key_action(
            report,
            client,
            injector,
            "Keyboard",
            "A repeat",
            Key::A,
            false,
            0,
        )?;
    }
    batches(report, client, injector)?;
    client
        .observe(
            report,
            "Mouse",
            "Boundary",
            &["Leave and hover"],
            "HOVER\tLEAVE",
            || injector.move_to_boundary(false),
        )
        .map_err(invalid_state)?;
    client
        .observe(
            report,
            "Mouse",
            "Boundary",
            &["Enter and hover"],
            "HOVER\tENTER",
            || injector.move_to_boundary(true),
        )
        .map_err(invalid_state)?;
    focus(report, client, injector)?;
    report.run(
        "Environment",
        "Extended fixtures",
        "Lock restoration",
        || injector.restore_locks().map_err(invalid_state),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modifier_fixtures_cover_every_left_subset_and_each_right_side() {
        let cases = modifier_cases();
        assert_eq!(cases.len(), 19);
        assert_eq!(
            cases[..15].iter().map(|case| case.mask).collect::<Vec<_>>(),
            (1..16).collect::<Vec<_>>()
        );
        assert_eq!(
            cases[15..]
                .iter()
                .map(|case| case.keys.as_slice())
                .collect::<Vec<_>>(),
            vec![
                &[Key::RightShift][..],
                &[Key::RightControl],
                &[Key::RightAlt],
                &[Key::RightSuper]
            ]
        );
        assert_eq!(
            mouse_target(Modifiers::SHIFT.bits()),
            (1, MouseButton::Left)
        );
        assert_eq!(
            mouse_target(Modifiers::ALT.bits()),
            (8, MouseButton::Button4)
        );
        assert!(!key_target(Modifiers::SUPER.bits()));
    }
}
