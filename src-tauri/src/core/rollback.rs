//! Motor transacional de alterações reversíveis.
//!
//! Ordem de cada alteração: ler o valor atual → gravar o registro (`pending`) em disco → aplicar →
//! marcar como `applied`. Se o app cair no meio, o valor original já está salvo e pode ser restaurado.

use super::error::{ApiError, Res};
use super::paths::{read_json, write_json, Paths};
use super::reg::{self, Hive, RegValue};
use super::sys::{devices, display, mouse, power, tasks};
use super::win::now_ms;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Uma alteração reversível: guarda o alvo, o valor anterior exato e o novo.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Registry {
        hive: Hive,
        path: String,
        name: String,
        before: Option<RegValue>,
        after: Option<RegValue>,
    },
    PowerScheme {
        before: String,
        after: String,
    },
    PowerSetting {
        scheme: String,
        subgroup: String,
        setting: String,
        before: (u32, u32),
        after: (u32, u32),
    },
    Mouse {
        before: [i32; 3],
        after: [i32; 3],
    },
    DisplayMode {
        device: String,
        before: display::Mode,
        after: display::Mode,
    },
    ScheduledTask {
        path: String,
        before: bool,
        after: bool,
    },
    /// Dispositivo fantasma removido; `backup` é a cópia do registro dele.
    Device {
        instance_id: String,
        name: String,
        backup: PathBuf,
    },
}

impl Change {
    pub fn registry(hive: Hive, path: &str, name: &str, after: Option<RegValue>) -> Res<Self> {
        Ok(Self::Registry { hive, path: path.into(), name: name.into(), before: reg::read(hive, path, name)?, after })
    }

    pub fn power_scheme(after: &str) -> Res<Self> {
        Ok(Self::PowerScheme { before: power::active()?, after: after.into() })
    }

    pub fn power_setting(scheme: &str, subgroup: &str, setting: &str, after: (u32, u32)) -> Res<Self> {
        Ok(Self::PowerSetting {
            scheme: scheme.into(),
            subgroup: subgroup.into(),
            setting: setting.into(),
            before: power::read_setting(scheme, subgroup, setting)?,
            after,
        })
    }

    pub fn mouse(after: [i32; 3]) -> Res<Self> {
        Ok(Self::Mouse { before: mouse::get()?, after })
    }

    pub fn display(device: &str, after: display::Mode) -> Res<Self> {
        Ok(Self::DisplayMode { device: device.into(), before: display::current_mode(device)?, after })
    }

    pub fn task(path: &str, after: bool) -> Res<Self> {
        Ok(Self::ScheduledTask { path: path.into(), before: tasks::is_enabled(path)?, after })
    }

    fn is_noop(&self) -> bool {
        match self {
            Self::Registry { before, after, .. } => before == after,
            Self::PowerScheme { before, after } => before == after,
            Self::PowerSetting { before, after, .. } => before == after,
            Self::Mouse { before, after } => before == after,
            Self::DisplayMode { before, after, .. } => before == after,
            Self::ScheduledTask { before, after, .. } => before == after,
            Self::Device { .. } => false,
        }
    }

    fn apply(&self) -> Res<()> {
        match self {
            Self::Registry { hive, path, name, after, .. } => set_reg(*hive, path, name, after),
            Self::PowerScheme { after, .. } => power::set_active(after),
            Self::PowerSetting { scheme, subgroup, setting, after, .. } => {
                power::write_setting(scheme, subgroup, setting, after.0, after.1)
            }
            Self::Mouse { after, .. } => mouse::set(*after),
            Self::DisplayMode { device, after, .. } => display::set_mode(device, *after),
            Self::ScheduledTask { path, after, .. } => tasks::set_enabled(path, *after),
            Self::Device { instance_id, backup, .. } => {
                devices::backup(instance_id, backup)?;
                devices::remove(instance_id)
            }
        }
    }

    fn revert(&self) -> Res<()> {
        match self {
            Self::Registry { hive, path, name, before, .. } => set_reg(*hive, path, name, before),
            Self::PowerScheme { before, after } => {
                power::set_active(before)?;
                power::drop_copy(after);
                Ok(())
            }
            Self::PowerSetting { scheme, subgroup, setting, before, .. } => {
                power::write_setting(scheme, subgroup, setting, before.0, before.1)
            }
            Self::Mouse { before, .. } => mouse::set(*before),
            Self::DisplayMode { device, before, .. } => display::set_mode(device, *before),
            Self::ScheduledTask { path, before, .. } => tasks::set_enabled(path, *before),
            Self::Device { instance_id, backup, .. } => devices::restore(instance_id, backup),
        }
    }

    /// Descrição legível do alvo, exibida no histórico.
    pub fn target(&self) -> String {
        match self {
            Self::Registry { hive, path, name, .. } => {
                let h = match hive {
                    Hive::Hkcu => "HKCU",
                    Hive::Hklm => "HKLM",
                    Hive::Hkcr => "HKCR",
                };
                format!(r"{h}\{path}\{name}")
            }
            Self::PowerScheme { .. } => "Plano de energia ativo".into(),
            Self::PowerSetting { scheme, setting, .. } => format!("Plano {scheme}, ajuste {setting}"),
            Self::Mouse { .. } => "Aceleração do ponteiro".into(),
            Self::DisplayMode { device, .. } => format!("Modo de vídeo de {device}"),
            Self::ScheduledTask { path, .. } => format!("Tarefa agendada {path}"),
            Self::Device { instance_id, .. } => instance_id.clone(),
        }
    }
}

fn set_reg(hive: Hive, path: &str, name: &str, v: &Option<RegValue>) -> Res<()> {
    match v {
        Some(v) => reg::write(hive, path, name, v),
        None => reg::delete_value(hive, path, name),
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    Applied,
    Reverted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: u64,
    pub ts: u64,
    pub module: String,
    pub title: String,
    pub target: String,
    pub status: Status,
    pub reverted_ts: Option<u64>,
    /// O efeito só aparece depois de reiniciar o PC.
    #[serde(default)]
    pub needs_reboot: bool,
    pub change: Change,
}

#[derive(Default, Serialize, Deserialize)]
struct History {
    version: u32,
    entries: Vec<Entry>,
}

pub struct Rollback {
    file: PathBuf,
    data: Mutex<History>,
}

const MAX_REVERTED: usize = 200;

impl Rollback {
    pub fn load(paths: &Paths) -> Self {
        let file = paths.file("rollback_history.json");
        let data = read_json::<History>(&file).unwrap_or_else(|| {
            // Um histórico ilegível ainda pode conter valores originais: guarda uma cópia em vez de sobrescrever.
            if file.exists() {
                let _ = std::fs::rename(&file, file.with_extension(format!("ilegivel-{}.json", now_ms())));
            }
            History::default()
        });
        Self { file, data: Mutex::new(data) }
    }

    fn save(&self, h: &mut History) -> Res<()> {
        h.version = 1;
        // Itens já revertidos viram só histórico; limita o tamanho do arquivo.
        let reverted = h.entries.iter().filter(|e| e.status == Status::Reverted).count();
        if reverted > MAX_REVERTED {
            let mut drop = reverted - MAX_REVERTED;
            h.entries.retain(|e| {
                let kill = drop > 0 && e.status == Status::Reverted;
                drop -= kill as usize;
                !kill
            });
        }
        write_json(&self.file, h)
            .map_err(|e| ApiError::from(e).context("Não foi possível gravar o histórico de restauração"))
    }

    /// Aplica com registro prévio. Alterações sem efeito não geram entrada e devolvem `None`.
    pub fn apply(&self, module: &str, title: &str, change: Change) -> Res<Option<u64>> {
        self.apply_with(module, title, change, false)
    }

    pub fn apply_with(&self, module: &str, title: &str, change: Change, needs_reboot: bool) -> Res<Option<u64>> {
        if change.is_noop() {
            return Ok(None);
        }
        let mut h = self.data.lock();
        let id = h.entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        h.entries.push(Entry {
            id,
            ts: now_ms(),
            module: module.into(),
            title: title.into(),
            target: change.target(),
            status: Status::Pending,
            reverted_ts: None,
            needs_reboot,
            change: change.clone(),
        });
        self.save(&mut h)?;
        match change.apply() {
            Ok(()) => {
                if let Some(e) = h.entries.iter_mut().find(|e| e.id == id) {
                    e.status = Status::Applied;
                }
                self.save(&mut h)?;
                Ok(Some(id))
            }
            Err(e) => {
                // Falha parcial: devolve o que tiver sido alterado e descarta a entrada.
                if !matches!(change, Change::Device { .. }) {
                    let _ = change.revert();
                }
                h.entries.retain(|e| e.id != id);
                self.save(&mut h)?;
                Err(e)
            }
        }
    }

    pub fn list(&self) -> Vec<Entry> {
        let mut v = self.data.lock().entries.clone();
        v.reverse();
        v
    }

    pub fn active_count(&self) -> usize {
        self.data.lock().entries.iter().filter(|e| e.status != Status::Reverted).count()
    }

    pub fn revert(&self, id: u64) -> Res<()> {
        let mut h = self.data.lock();
        let e = h
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| ApiError::invalid("Alteração não encontrada no histórico"))?;
        if e.status == Status::Reverted {
            return Ok(());
        }
        e.change.revert()?;
        e.status = Status::Reverted;
        e.reverted_ts = Some(now_ms());
        self.save(&mut h)
    }

    /// Desfaz da mais nova para a mais antiga, para que vários ajustes no mesmo alvo terminem no original.
    pub fn revert_all(&self, module: Option<&str>) -> (usize, Vec<String>) {
        let ids: Vec<(u64, String)> = self
            .data
            .lock()
            .entries
            .iter()
            .rev()
            .filter(|e| e.status != Status::Reverted && module.is_none_or(|m| m == e.module))
            .map(|e| (e.id, e.title.clone()))
            .collect();
        let mut ok = 0;
        let mut errors = vec![];
        for (id, title) in ids {
            match self.revert(id) {
                Ok(()) => ok += 1,
                Err(e) => errors.push(format!("{title}: {e}")),
            }
        }
        (ok, errors)
    }

    /// Entrada ativa mais antiga de um alvo: guarda o valor original de fábrica dele.
    pub fn find_active(&self, target: &str) -> Option<Entry> {
        self.data.lock().entries.iter().find(|e| e.status != Status::Reverted && e.target == target).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    const K: &str = r"Software\alkaline-test\rollback";

    fn engine(tag: &str) -> (Rollback, Paths) {
        let p = Paths::at(temp_dir(tag));
        (Rollback::load(&p), p)
    }
    fn set(v: u32) -> Option<RegValue> {
        Some(RegValue::Dword(v))
    }
    fn change(name: &str, v: Option<RegValue>) -> Change {
        Change::registry(Hive::Hkcu, K, name, v).unwrap()
    }

    #[test]
    fn desfaz_individual_inclusive_valor_que_nao_existia() {
        let (rb, _) = engine("rb1");
        reg::delete_value(Hive::Hkcu, K, "novo").unwrap();
        let id = rb.apply("t", "cria", change("novo", set(5))).unwrap().unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "novo"), Some(5));
        rb.revert(id).unwrap();
        assert_eq!(reg::read(Hive::Hkcu, K, "novo").unwrap(), None);
        rb.revert(id).unwrap(); // idempotente
    }

    #[test]
    fn desfazer_tudo_volta_ao_original_mesmo_com_varias_camadas() {
        let (rb, _) = engine("rb2");
        reg::write(Hive::Hkcu, K, "x", &RegValue::Dword(1)).unwrap();
        for v in [2, 3, 4] {
            rb.apply("t", "x", change("x", set(v))).unwrap();
        }
        rb.apply("outro", "y", change("y", set(9))).unwrap();
        assert_eq!(rb.active_count(), 4);
        let (n, errs) = rb.revert_all(Some("t"));
        assert_eq!((n, errs.len()), (3, 0));
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "x"), Some(1));
        assert_eq!(rb.active_count(), 1);
        rb.revert_all(None);
        assert_eq!(reg::read(Hive::Hkcu, K, "y").unwrap(), None);
    }

    #[test]
    fn historico_sobrevive_a_reinicio_do_app() {
        let (rb, p) = engine("rb3");
        reg::write(Hive::Hkcu, K, "z", &RegValue::Sz("antes".into())).unwrap();
        let id = rb.apply("t", "z", change("z", Some(RegValue::Sz("depois".into())))).unwrap().unwrap();
        drop(rb);
        let rb = Rollback::load(&p);
        assert_eq!(rb.list()[0].status, Status::Applied);
        rb.revert(id).unwrap();
        assert_eq!(reg::read_str(Hive::Hkcu, K, "z").as_deref(), Some("antes"));
    }

    #[test]
    fn sem_mudanca_nao_gera_entrada_e_falha_nao_deixa_rastro() {
        let (rb, _) = engine("rb4");
        reg::write(Hive::Hkcu, K, "w", &RegValue::Dword(1)).unwrap();
        assert!(rb.apply("t", "w", change("w", set(1))).unwrap().is_none());
        let bad = Change::PowerScheme { before: power::BALANCED.into(), after: "invalido".into() };
        assert!(rb.apply("t", "bad", bad).is_err());
        assert!(rb.list().is_empty());
    }

    #[test]
    fn registro_e_gravado_antes_de_aplicar() {
        // Uma entrada `pending` deixada por uma queda continua reversível.
        let (rb, p) = engine("rb5");
        reg::write(Hive::Hkcu, K, "p", &RegValue::Dword(1)).unwrap();
        let c = change("p", set(2));
        let h = History {
            version: 1,
            entries: vec![Entry {
                id: 1,
                ts: 0,
                module: "t".into(),
                title: "p".into(),
                target: c.target(),
                status: Status::Pending,
                reverted_ts: None,
                needs_reboot: false,
                change: c.clone(),
            }],
        };
        drop(rb);
        write_json(&p.file("rollback_history.json"), &h).unwrap();
        c.apply().unwrap();
        let rb = Rollback::load(&p);
        assert_eq!(rb.active_count(), 1);
        assert_eq!(rb.revert_all(None).0, 1);
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "p"), Some(1));
    }
}
