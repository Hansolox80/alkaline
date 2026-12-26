//! Preparation for removing the app, called by the uninstaller (`installer/alkaline.nsi`).
//!
//! What depends on alkaline is always undone: starting with Windows, the firewall rules, game profiles, Eco Mode, the
//! mode for AI and the GPU limit. The settings that the person changed in Windows go back to the original only if they ask for it.

use crate::core::config::Config;
use crate::core::elevation::{is_elevated, run_as_admin};
use crate::core::paths::Paths;
use crate::core::rollback::{Entry, Rollback};
use crate::core::win::wide;
use crate::core::{autostart, errlog};
use crate::i18n::{msg, Text};
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
};

/// It can be removed.
const DONE: i32 = 0;
/// It can be removed, but something didn't go back to the original: the history has to stay.
const KEEP_DATA: i32 = 1;
/// The person chose not to remove it.
const CANCEL: i32 = 2;

const OURS: [&str; 7] = ["autostart", "remote", "profiles", "eco", "tuning", "ai_mode", "ai_share"];

/// Bringing back phantom devices and stuck COM numbers (`usbcom`) wouldn't help anyone.
fn undoes(module: &str, restore: bool) -> bool {
    OURS.contains(&module) || (restore && module != "usbcom")
}

/// Undoes whatever is possible and returns what is still in effect.
fn pass(paths: &Paths, restore: bool) -> Vec<Text> {
    let rb = Rollback::load(paths);
    let ours = |e: &Entry| undoes(&e.module, restore);
    rb.revert_where(ours);
    let mut left: Vec<Text> = rb.list().into_iter().filter(|e| e.is_active() && ours(e)).map(|e| e.title).collect();
    if autostart::forget().is_err() {
        left.push(msg::autostart_title());
    }
    left.dedup();
    left
}

pub fn run(args: &[String]) -> i32 {
    let has = |name: &str| args.iter().any(|a| a == name);
    let (restore, quiet) = (has("--restore"), has("--quiet"));
    // The account that confirms the Administrator mode may be another one: the data folder comes from whoever is
    // removing the app.
    let data = args.iter().position(|a| a == "--data").and_then(|i| args.get(i + 1));
    let paths = data.map_or_else(Paths::discover, |d| Paths::at(PathBuf::from(d)));
    errlog::install(&paths.root);
    Config::load(&paths).speak();

    let mut left = pass(&paths, restore);
    if !left.is_empty() && !quiet && !is_elevated() {
        let flag = if restore { " --restore" } else { "" };
        let params = format!("--uninstall --quiet{flag} --data \"{}\"", paths.undo.display());
        if run_as_admin(&params, true).is_ok() {
            left = pass(&paths, restore);
        }
    }
    if left.is_empty() {
        DONE
    } else if quiet || go_on(&left) {
        KEEP_DATA
    } else {
        CANCEL
    }
}

fn go_on(left: &[Text]) -> bool {
    let mut list = left.iter().take(8).map(|t| format!("•  {t}")).collect::<Vec<_>>();
    if left.len() > 8 {
        list.push(format!("•  {}", msg::uninstall_more(left.len() - 8)));
    }
    let text = wide(&msg::uninstall_left(list.join("\n")).to_string());
    let title = wide(&msg::uninstall_title().to_string());
    let style = MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), style) == IDYES }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use crate::core::reg::{self, Hive, RegValue};
    use crate::core::rollback::Change;

    #[test]
    fn deleting_the_data_leaves_no_folder_of_alkaline() {
        let script = include_str!("../installer/alkaline.nsi");
        let from = script.find("${If} $DeleteData = ${BST_CHECKED}").unwrap();
        let part = &script[from..from + script[from..].find("${EndIf}").unwrap()];
        // The data, what alkaline installed, and the browser of the window.
        for folder in [r"$APPDATA\${NAME}", r"$LOCALAPPDATA\${NAME}", r"$LOCALAPPDATA\{{bundle_id}}"] {
            assert!(part.contains(&format!("RMDir /r \"{folder}\"")), "{folder}");
        }
    }

    #[test]
    fn undoes_what_depends_on_the_app_and_the_rest_only_when_asked() {
        const K: &str = r"Software\alkaline-test\uninstall";
        let read = |n: &str| reg::read_u32(Hive::Hkcu, K, n);
        let dir = temp_dir("uninstall");
        let paths = Paths::at(dir.clone());
        for n in ["eco", "optimizer", "usbcom"] {
            reg::write(Hive::Hkcu, K, n, &RegValue::Dword(1)).unwrap();
            let c = Change::registry(Hive::Hkcu, K, n, Some(RegValue::Dword(2))).unwrap();
            Rollback::load(&paths).apply(n, n, c).unwrap();
        }
        let args = |restore: &str| [restore, "--quiet", "--data", &dir.to_string_lossy()].map(String::from);
        assert_eq!(run(&args("")), DONE);
        assert_eq!((read("eco"), read("optimizer"), read("usbcom")), (Some(1), Some(2), Some(2)));
        assert_eq!(run(&args("--restore")), DONE);
        assert_eq!((read("eco"), read("optimizer"), read("usbcom")), (Some(1), Some(1), Some(2)));
        for n in ["eco", "optimizer", "usbcom"] {
            reg::delete_value(Hive::Hkcu, K, n).unwrap();
        }
    }
}
