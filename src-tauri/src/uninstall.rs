//! Preparo para a remoção do app, chamado pelo desinstalador (`installer/alkaline.nsi`).
//!
//! O que depende do alkaline sempre é desfeito: abrir com o Windows, regra do firewall, perfis de jogo, Modo Eco e
//! limite da GPU. Os ajustes que a pessoa fez no Windows voltam ao original só se ela pedir.

use crate::core::elevation::{is_elevated, run_as_admin};
use crate::core::paths::Paths;
use crate::core::rollback::{Entry, Rollback};
use crate::core::win::wide;
use crate::core::{autostart, errlog};
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
};

/// Pode remover.
const DONE: i32 = 0;
/// Pode remover, mas alguma coisa não voltou ao original: o histórico precisa ficar.
const KEEP_DATA: i32 = 1;
/// A pessoa preferiu não remover.
const CANCEL: i32 = 2;

const OURS: [&str; 5] = ["autostart", "remote", "profiles", "eco", "tuning"];

/// Trazer de volta aparelhos fantasmas e números COM presos (`usbcom`) não ajudaria ninguém.
fn undoes(module: &str, restore: bool) -> bool {
    OURS.contains(&module) || (restore && module != "usbcom")
}

/// Desfaz o que for possível e devolve o que continuou valendo.
fn pass(paths: &Paths, restore: bool) -> Vec<String> {
    let rb = Rollback::load(paths);
    let ours = |e: &Entry| undoes(&e.module, restore);
    rb.revert_where(ours);
    let mut left: Vec<String> = rb.list().into_iter().filter(|e| e.is_active() && ours(e)).map(|e| e.title).collect();
    if autostart::forget().is_err() {
        left.push("Abrir o alkaline com o Windows".into());
    }
    left.dedup();
    left
}

pub fn run(args: &[String]) -> i32 {
    let has = |name: &str| args.iter().any(|a| a == name);
    let (restore, quiet) = (has("--restore"), has("--quiet"));
    // A conta que confirma o modo Administrador pode ser outra: a pasta de dados vem de quem está removendo.
    let data = args.iter().position(|a| a == "--data").and_then(|i| args.get(i + 1));
    let paths = data.map_or_else(Paths::discover, |d| Paths::at(PathBuf::from(d)));
    errlog::install(&paths.root);

    let mut left = pass(&paths, restore);
    if !left.is_empty() && !quiet && !is_elevated() {
        let flag = if restore { " --restore" } else { "" };
        let params = format!("--uninstall --quiet{flag} --data \"{}\"", paths.root.display());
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

fn go_on(left: &[String]) -> bool {
    let mut list = left.iter().take(8).map(|t| format!("•  {t}")).collect::<Vec<_>>().join("\n");
    if left.len() > 8 {
        list += &format!("\n•  e mais {}", left.len() - 8);
    }
    let text = wide(&format!(
        "Estes ajustes não voltaram ao valor original:\n\n{list}\n\n\
         Remover o alkaline mesmo assim? O histórico com os valores originais continua guardado neste PC."
    ));
    let title = wide("Remover o alkaline");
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
    fn desfaz_o_que_depende_do_app_e_o_resto_so_se_pedirem() {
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
