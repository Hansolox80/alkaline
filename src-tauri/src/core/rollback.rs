//! Motor transacional de alterações reversíveis.
//!
//! Ordem de cada alteração: ler o valor atual → gravar o registro (`pending`) em disco → aplicar →
//! marcar como `applied`. Se o app cair no meio, o valor original já está salvo e pode ser restaurado.

use super::error::{ApiError, Res};
use super::gpuctl;
use super::paths::{insist, write_json, Paths};
use super::reg::{self, Hive, RegValue};
use super::sys::{devices, display, firewall, mouse, power, tasks};
use super::win::{boot_id, boot_time_ms, now_ms};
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
    /// Tarefa agendada criada pelo próprio alkaline; guarda a definição inteira.
    TaskDefinition {
        path: String,
        before: Option<String>,
        after: Option<String>,
    },
    /// Dispositivo fantasma removido; `backup` é a cópia do registro dele.
    Device {
        instance_id: String,
        name: String,
        backup: PathBuf,
    },
    /// Limite de energia ou de clock da GPU. Ausente = padrão da placa. O driver o esquece ao reiniciar o PC.
    GpuLimit {
        gpu: String,
        name: String,
        before: Option<f64>,
        after: Option<f64>,
        #[serde(default)]
        unit: gpuctl::Unit,
    },
    /// Entrada da rede local liberada no Firewall do Windows para um programa.
    Firewall {
        app: String,
        /// Havia regras ligadas que o bloqueavam.
        blocked: bool,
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

    pub fn task_definition(path: &str, after: Option<String>) -> Self {
        Self::TaskDefinition { path: path.into(), before: tasks::definition(path), after }
    }

    pub fn gpu_limit(gpu: &str, after: Option<f64>) -> Res<Self> {
        let g = gpuctl::find(gpu)?;
        let unit = g.limit.as_ref().map(|l| l.unit).unwrap_or_default();
        Ok(Self::GpuLimit { gpu: gpu.into(), before: g.applied(), name: g.name, after, unit })
    }

    /// Uma alteração para cada placa com limite ajustável. `f` devolve o novo valor; `None` = padrão da placa.
    pub fn gpu_limits(f: impl Fn(&gpuctl::Limit) -> Option<f64>) -> Res<Vec<Self>> {
        Ok(gpuctl::list()?
            .into_iter()
            .filter_map(|g| {
                let l = g.limit.as_ref()?;
                let (after, unit) = (f(l), l.unit);
                Some(Self::GpuLimit { before: g.applied(), gpu: g.key, name: g.name, after, unit })
            })
            .collect())
    }

    pub fn firewall(app: &str) -> Res<Self> {
        Ok(Self::Firewall { app: app.into(), blocked: firewall::has_blocks(app)? })
    }

    /// Some sozinha quando o PC reinicia.
    fn is_volatile(&self) -> bool {
        matches!(self, Self::GpuLimit { .. })
    }

    fn is_noop(&self) -> bool {
        match self {
            Self::Registry { before, after, .. } => before == after,
            Self::PowerScheme { before, after } => before == after,
            Self::PowerSetting { before, after, .. } => before == after,
            Self::Mouse { before, after } => before == after,
            Self::DisplayMode { before, after, .. } => before == after,
            Self::ScheduledTask { before, after, .. } => before == after,
            Self::TaskDefinition { before, after, .. } => before == after,
            Self::Device { .. } => false,
            Self::GpuLimit { before, after, .. } => before == after,
            Self::Firewall { .. } => false,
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
            Self::TaskDefinition { path, after, .. } => tasks::define(path, after.as_deref()),
            Self::Device { instance_id, backup, .. } => {
                devices::backup(instance_id, backup)?;
                devices::remove(instance_id)
            }
            Self::GpuLimit { gpu, after, unit, .. } => gpuctl::set_limit(gpu, *after, *unit),
            Self::Firewall { app, .. } => firewall::allow(app),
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
            Self::TaskDefinition { path, before, .. } => tasks::define(path, before.as_deref()),
            Self::Device { instance_id, backup, .. } => devices::restore(instance_id, backup),
            Self::GpuLimit { gpu, before, unit, .. } => gpuctl::set_limit(gpu, *before, *unit),
            Self::Firewall { app, blocked } => firewall::disallow(app, *blocked),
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
            Self::ScheduledTask { path, .. } | Self::TaskDefinition { path, .. } => format!("Tarefa agendada {path}"),
            Self::Device { instance_id, .. } => instance_id.clone(),
            Self::GpuLimit { name, .. } => format!("Limite da {name}"),
            Self::Firewall { app, .. } => format!("Firewall do Windows, entrada de {app}"),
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
    /// Inicialização do Windows em que valeu; só nas alterações que somem ao reiniciar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot: Option<u64>,
    pub change: Change,
}

impl Entry {
    pub fn is_active(&self) -> bool {
        self.status != Status::Reverted
    }
}

#[derive(Default, Serialize, Deserialize)]
struct History {
    version: u32,
    entries: Vec<Entry>,
}

pub struct Rollback {
    file: PathBuf,
    data: Mutex<History>,
    /// O arquivo existe, mas não abriu. Gravar por cima perderia os valores originais que estão nele.
    blocked: bool,
    /// Cópia de um histórico que não pôde ser lido nesta abertura.
    lost: Option<PathBuf>,
}

const MAX_REVERTED: usize = 200;

impl Rollback {
    pub fn load(paths: &Paths) -> Self {
        let file = paths.file("rollback_history.json");
        let (mut data, mut blocked, mut lost) = (History::default(), false, None);
        match insist(|| std::fs::read(&file)) {
            Ok(b) => match serde_json::from_slice(&b) {
                Ok(h) => data = h,
                // Um histórico ilegível ainda pode conter valores originais: guarda uma cópia em vez de sobrescrever.
                Err(_) => {
                    let copy = file.with_extension(format!("ilegivel-{}.json", now_ms()));
                    blocked = std::fs::rename(&file, &copy).is_err();
                    lost = Some(if blocked { file.clone() } else { copy });
                }
            },
            Err(e) => blocked = e.kind() != std::io::ErrorKind::NotFound,
        }
        expire(&mut data, boot_id());
        Self { file, data: Mutex::new(data), blocked, lost }
    }

    pub fn lost(&self) -> Option<&PathBuf> {
        self.lost.as_ref()
    }

    fn save(&self, h: &mut History) -> Res<()> {
        if self.blocked {
            return Err(ApiError::new(
                "O histórico de restauração está bloqueado por outro programa, então nada foi alterado. \
                 Feche o alkaline e abra de novo.",
            ));
        }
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
            boot: change.is_volatile().then(boot_id),
            change: change.clone(),
        });
        if let Err(e) = self.save(&mut h) {
            // Sem o registro em disco, a alteração não acontece.
            h.entries.pop();
            return Err(e);
        }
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
        self.data.lock().entries.iter().filter(|e| e.is_active()).count()
    }

    /// Alterações de um módulo que ainda valem, da mais nova para a mais antiga.
    pub fn active_of(&self, module: &str) -> Vec<Entry> {
        self.data.lock().entries.iter().rev().filter(|e| e.is_active() && e.module == module).cloned().collect()
    }

    /// Altera só enquanto `f` roda. O valor original fica gravado em disco nesse intervalo e o histórico não guarda rastro.
    pub fn temporarily<T>(&self, module: &str, title: &str, change: Change, f: impl FnOnce() -> Res<T>) -> Res<T> {
        let id = self.apply(module, title, change)?;
        let r = f();
        if let Some(id) = id {
            self.revert(id)?;
            let mut h = self.data.lock();
            h.entries.retain(|e| e.id != id);
            self.save(&mut h)?;
        }
        r
    }

    /// Volta ao que havia antes da alteração. As mais novas no mesmo alvo saem junto: elas partiram de um valor
    /// que deixa de existir.
    pub fn revert(&self, id: u64) -> Res<()> {
        let mut h = self.data.lock();
        let e = h
            .entries
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| ApiError::invalid("Alteração não encontrada no histórico"))?;
        if !e.is_active() {
            return Ok(());
        }
        let target = e.target.clone();
        let layers: Vec<usize> = (0..h.entries.len())
            .rev()
            .filter(|i| h.entries[*i].is_active() && h.entries[*i].id >= id && h.entries[*i].target == target)
            .collect();
        for i in layers {
            h.entries[i].change.revert()?;
            h.entries[i].status = Status::Reverted;
            h.entries[i].reverted_ts = Some(now_ms());
            self.save(&mut h)?;
        }
        Ok(())
    }

    /// Desfaz da mais nova para a mais antiga, para que vários ajustes no mesmo alvo terminem no original.
    pub fn revert_all(&self, module: Option<&str>) -> (usize, Vec<String>) {
        self.revert_where(|e| module.is_none_or(|m| m == e.module))
    }

    pub fn revert_where(&self, f: impl Fn(&Entry) -> bool) -> (usize, Vec<String>) {
        let ids: Vec<(u64, String)> = self
            .data
            .lock()
            .entries
            .iter()
            .rev()
            .filter(|e| e.is_active() && f(e))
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
        self.data.lock().entries.iter().find(|e| e.is_active() && e.target == target).cloned()
    }
}

/// O que não sobrevive a reiniciar o PC já voltou ao original sozinho.
fn expire(h: &mut History, boot: u64) {
    for e in h.entries.iter_mut().filter(|e| e.is_active() && e.boot.is_some_and(|b| b != boot)) {
        e.status = Status::Reverted;
        e.reverted_ts = Some(boot_time_ms());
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
    fn sem_registro_em_disco_nada_muda() {
        let p = Paths::at(temp_dir("rb-bloq"));
        reg::delete_value(Hive::Hkcu, K, "bloq").unwrap();
        // Uma pasta no lugar do arquivo: existe, mas não abre.
        std::fs::create_dir(p.file("rollback_history.json")).unwrap();
        let rb = Rollback::load(&p);
        assert!(rb.apply("t", "x", change("bloq", set(1))).is_err());
        assert_eq!(reg::read(Hive::Hkcu, K, "bloq").unwrap(), None);
        assert_eq!(rb.active_count(), 0, "o que não aconteceu não aparece na lista");
    }

    #[test]
    fn historico_ilegivel_e_guardado() {
        let p = Paths::at(temp_dir("rb-lixo"));
        std::fs::write(p.file("rollback_history.json"), b"{\"version\":1,\"entries\":[{\"id\":").unwrap();
        let rb = Rollback::load(&p);
        assert!(std::fs::read_to_string(rb.lost().unwrap()).unwrap().starts_with("{\"version\""));
        assert!(!p.file("rollback_history.json").exists() && rb.save(&mut rb.data.lock()).is_ok());
        assert!(Rollback::load(&p).lost().is_none());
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
                boot: None,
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

    #[test]
    fn desfazer_uma_camada_antiga_leva_as_novas_junto() {
        let (rb, _) = engine("camadas");
        let set = |v: u32| {
            let c = Change::registry(Hive::Hkcu, K, "camada", Some(RegValue::Dword(v))).unwrap();
            rb.apply("t", "camada", c).unwrap().unwrap()
        };
        let _ = reg::delete_value(Hive::Hkcu, K, "camada");
        let (a, b, c) = (set(1), set(2), set(3));
        rb.revert(b).unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "camada"), Some(1));
        assert_eq!(rb.active_count(), 1);
        rb.revert(c).unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "camada"), Some(1));
        rb.revert(a).unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "camada"), None);
        assert_eq!(rb.active_count(), 0);
    }

    #[test]
    fn alteracao_temporaria_nao_deixa_rastro() {
        let (rb, _) = engine("rb6");
        reg::write(Hive::Hkcu, K, "t", &RegValue::Dword(7)).unwrap();
        let seen = rb.temporarily("t", "t", change("t", set(0)), || Ok(reg::read_u32(Hive::Hkcu, K, "t"))).unwrap();
        assert_eq!(seen, Some(0));
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "t"), Some(7));
        assert!(rb.list().is_empty());
        // Volta ao original também quando a operação falha.
        assert!(rb.temporarily("t", "t", change("t", set(0)), || Err::<(), _>(ApiError::new("x"))).is_err());
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "t"), Some(7));
    }

    #[test]
    fn limite_de_gpu_expira_ao_reiniciar() {
        let unit = gpuctl::Unit::Watts;
        let c = Change::GpuLimit { gpu: "g".into(), name: "GPU".into(), before: None, after: Some(90.0), unit };
        let e = |id, boot| Entry {
            id,
            ts: 0,
            module: "tuning".into(),
            title: "x".into(),
            target: c.target(),
            status: Status::Applied,
            reverted_ts: None,
            needs_reboot: false,
            boot,
            change: c.clone(),
        };
        let mut h = History { version: 1, entries: vec![e(1, Some(4)), e(2, Some(5)), e(3, None)] };
        expire(&mut h, 5);
        let st: Vec<_> = h.entries.iter().map(|e| e.is_active()).collect();
        assert_eq!(st, [false, true, true]);
    }
}
