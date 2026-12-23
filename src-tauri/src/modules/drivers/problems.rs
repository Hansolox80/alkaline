//! Problem codes of Device Manager, with what to do in each case.

use crate::i18n::Key;

/// `(what happened, what to do)`.
pub fn explain(code: u32) -> (Key, Key) {
    match code {
        1 => (Key::problem_1, Key::fix_install),
        3 => (Key::problem_3, Key::fix_close_programs),
        9 => (Key::problem_9, Key::fix_other_pc),
        10 => (Key::problem_10, Key::fix_port),
        12 | 16 | 34 | 36 => (Key::problem_12, Key::fix_slot),
        14 => (Key::problem_14, Key::fix_restart_windows),
        18 | 37 | 39 | 40 | 41 => (Key::problem_18, Key::fix_reinstall_site),
        19 => (Key::problem_19, Key::fix_uninstall),
        21 | 47 => (Key::problem_21, Key::fix_reconnect),
        22 => (Key::problem_22, Key::fix_enable),
        24 => (Key::problem_24, Key::fix_cable),
        28 => (Key::problem_28, Key::fix_optional),
        29 => (Key::problem_29, Key::fix_bios_enable),
        31 => (Key::problem_31, Key::fix_reinstall),
        32 => (Key::problem_32, Key::fix_reinstall),
        33 | 35 => (Key::problem_33, Key::fix_update_bios),
        38 | 42 | 44 | 54 => (Key::problem_38, Key::fix_restart),
        43 => (Key::problem_43, Key::fix_restart_reinstall),
        46 => (Key::problem_46, Key::fix_nothing),
        48 => (Key::problem_48, Key::fix_newer),
        49 => (Key::problem_49, Key::fix_ghosts),
        50 | 56 => (Key::problem_50, Key::fix_wait),
        51 => (Key::problem_51, Key::fix_others),
        52 => (Key::problem_52, Key::fix_unsigned),
        53 => (Key::problem_53, Key::fix_nothing_common),
        55 => (Key::problem_55, Key::fix_unlock),
        _ => (Key::problem_other, Key::fix_reinstall),
    }
}

pub const SOFTWARE: Key = Key::fix_software;

/// Situations that go away by themselves or aren't errors.
pub fn harmless(code: u32) -> bool {
    matches!(code, 0 | 45 | 46 | 53 | 55)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_guidance() {
        for c in 0..70 {
            let (what, fix) = explain(c);
            assert!(what != fix && fix.to_string().ends_with('.'), "{c}");
        }
        assert!(explain(28).0.has("No driver"));
        assert!(harmless(45) && !harmless(43) && !harmless(22));
    }
}
