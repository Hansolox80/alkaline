//! Ajustes do Windows relacionados a jogos: leitura do estado real e a alteração reversível de cada um.

use super::{mouse, power};
use crate::core::error::{ApiError, Res};
use crate::core::providers::d3dkmt;
use crate::core::reg::{self, Hive, RegValue};
use crate::core::rollback::{Change, Entry, Rollback};
use serde::{Deserialize, Serialize};

const GAMEBAR: &str = r"Software\Microsoft\GameBar";
const GAME_STORE: &str = r"System\GameConfigStore";
const GAME_DVR: &str = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
const GFX: &str = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
const DX_USER: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
const DX_GLOBAL: &str = "DirectXUserGlobalSettings";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tweak {
    HighPerformance,
    GameMode,
    DisableGameDvr,
    Hags,
    WindowedOptimizations,
    DisableMouseAccel,
}

pub const ALL: [Tweak; 6] = [
    Tweak::HighPerformance,
    Tweak::GameMode,
    Tweak::DisableGameDvr,
    Tweak::Hags,
    Tweak::WindowedOptimizations,
    Tweak::DisableMouseAccel,
];

impl Tweak {
    pub fn title(self) -> &'static str {
        match self {
            Self::HighPerformance => "Plano Alto Desempenho",
            Self::GameMode => "Modo de Jogo",
            Self::DisableGameDvr => "Captura da Game Bar desativada (Game DVR)",
            Self::Hags => "Agendamento de GPU acelerado por hardware (HAGS)",
            Self::WindowedOptimizations => "Otimizações para jogos em janela",
            Self::DisableMouseAccel => "Aceleração do mouse desativada",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Self::HighPerformance => {
                "Mantém a CPU pronta para subir o clock sem atraso. Aumenta o consumo em repouso; em notebooks, use na tomada."
            }
            Self::GameMode => "Prioriza o jogo em primeiro plano e adia tarefas do Windows Update durante a partida.",
            Self::DisableGameDvr => {
                "Desliga a gravação de jogos do Windows, que reserva GPU e disco. Win + Alt + R deixa de gravar."
            }
            Self::Hags => {
                "Passa o agendamento da fila de quadros para a própria GPU. É requisito do DLSS Frame Generation."
            }
            Self::WindowedOptimizations => {
                "Usa o modelo de apresentação moderno em jogos DirectX 10/11 em janela, com menos latência."
            }
            Self::DisableMouseAccel => {
                "O cursor passa a seguir a distância real do movimento, sem variar com a velocidade."
            }
        }
    }
    pub fn needs_admin(self) -> bool {
        matches!(self, Self::Hags)
    }
    pub fn needs_reboot(self) -> bool {
        matches!(self, Self::Hags)
    }

    /// `Ok(true)` = ajuste recomendado já está ativo.
    pub fn is_on(self) -> Res<bool> {
        let u = |h, k, n| reg::read_u32(h, k, n);
        Ok(match self {
            Self::HighPerformance => {
                let a = power::active()?;
                a == power::HIGH_PERFORMANCE || a == power::ULTIMATE || is_performance_copy(&a)
            }
            // Ausente significa ligado: é o padrão desde o Windows 10 1809.
            Self::GameMode => u(Hive::Hkcu, GAMEBAR, "AutoGameModeEnabled").unwrap_or(1) != 0,
            Self::DisableGameDvr => {
                u(Hive::Hkcu, GAME_STORE, "GameDVR_Enabled").unwrap_or(1) == 0
                    && u(Hive::Hkcu, GAME_DVR, "AppCaptureEnabled").unwrap_or(1) == 0
            }
            Self::Hags => {
                let now = d3dkmt::hw_sched_any();
                if !now.supported {
                    return Err(ApiError::unsupported("O driver ou a GPU não oferece HAGS neste PC."));
                }
                // O registro guarda a escolha, que só vale depois de reiniciar. Ausente = padrão do driver.
                u(Hive::Hklm, GFX, "HwSchMode").map_or(now.enabled, |v| v == 2)
            }
            Self::WindowedOptimizations => {
                let s = reg::read_str(Hive::Hkcu, DX_USER, DX_GLOBAL).unwrap_or_default();
                get_pair(&s, "SwapEffectUpgradeEnable").as_deref() == Some("1")
            }
            Self::DisableMouseAccel => mouse::get()? == [0, 0, 0],
        })
    }

    /// Alterações necessárias para ligar (`on`) ou desligar o ajuste recomendado.
    pub fn changes(self, on: bool) -> Res<Vec<Change>> {
        let dw = |v: u32| Some(RegValue::Dword(v));
        Ok(match self {
            Self::HighPerformance => {
                let g = if on { power::ensure_scheme(power::HIGH_PERFORMANCE)? } else { power::BALANCED.to_string() };
                vec![Change::power_scheme(&g)?]
            }
            Self::GameMode => vec![
                Change::registry(Hive::Hkcu, GAMEBAR, "AutoGameModeEnabled", dw(on as u32))?,
                Change::registry(Hive::Hkcu, GAMEBAR, "AllowAutoGameMode", dw(on as u32))?,
            ],
            Self::DisableGameDvr => vec![
                Change::registry(Hive::Hkcu, GAME_STORE, "GameDVR_Enabled", dw(!on as u32))?,
                Change::registry(Hive::Hkcu, GAME_DVR, "AppCaptureEnabled", dw(!on as u32))?,
            ],
            Self::Hags => vec![Change::registry(Hive::Hklm, GFX, "HwSchMode", dw(if on { 2 } else { 1 }))?],
            Self::WindowedOptimizations => {
                let s = reg::read_str(Hive::Hkcu, DX_USER, DX_GLOBAL).unwrap_or_default();
                let new = set_pair(&s, "SwapEffectUpgradeEnable", if on { "1" } else { "0" });
                vec![Change::registry(Hive::Hkcu, DX_USER, DX_GLOBAL, Some(RegValue::Sz(new)))?]
            }
            Self::DisableMouseAccel => {
                vec![Change::mouse(if on { [0, 0, 0] } else { [6, 10, 1] })?]
            }
        })
    }
}

impl Tweak {
    /// O que o alkaline alterou neste ajuste e ainda vale. Mudanças temporárias dos perfis não contam.
    pub fn active(self, rb: &Rollback) -> Vec<Entry> {
        let targets: Vec<String> = self.changes(false).unwrap_or_default().iter().map(|c| c.target()).collect();
        rb.list()
            .into_iter()
            .filter(|e| e.is_active() && e.module != "profiles" && targets.contains(&e.target))
            .collect()
    }

    /// Volta ao que era antes do alkaline. Devolve quantas alterações foram desfeitas.
    pub fn undo(self, rb: &Rollback) -> Res<usize> {
        let ids: Vec<u64> = self.active(rb).iter().map(|e| e.id).collect();
        for id in &ids {
            rb.revert(*id)?;
        }
        Ok(ids.len())
    }

    /// Liga ou desliga. Quando o estado pedido é o original, desfaz em vez de empilhar outra alteração.
    pub fn set(self, rb: &Rollback, module: &str, on: bool) -> Res<usize> {
        if self.is_on()? == on {
            return Ok(0);
        }
        let mut n = self.undo(rb)?;
        if self.is_on()? != on {
            for c in self.changes(on)? {
                n += rb.apply_with(module, self.title(), c, self.needs_reboot())?.is_some() as usize;
            }
        }
        Ok(n)
    }

    /// A escolha já foi feita, mas o Windows só a aplica depois de reiniciar.
    pub fn pending(self) -> bool {
        self == Self::Hags && self.is_on().is_ok_and(|on| on != d3dkmt::hw_sched_any().enabled)
    }
}

/// A captura contínua ("gravar o que aconteceu") está ligada. Vem desligada de fábrica.
pub fn records_background() -> bool {
    reg::read_u32(Hive::Hkcu, GAME_DVR, "HistoricalCaptureEnabled").unwrap_or(0) != 0
        && Tweak::DisableGameDvr.is_on().is_ok_and(|off| !off)
}

/// Cópias do Alto Desempenho criadas por `powercfg -duplicatescheme` têm outro GUID e o mesmo nome.
fn is_performance_copy(guid: &str) -> bool {
    power::list().iter().any(|s| {
        s.guid == guid && {
            let n = s.name.to_lowercase();
            n.contains("alto desempenho")
                || n.contains("high performance")
                || n.contains("desempenho máximo")
                || n.contains("ultimate")
        }
    })
}

/// O valor é uma lista "Chave=Valor;" compartilhada com outros ajustes gráficos.
fn get_pair(s: &str, key: &str) -> Option<String> {
    s.split(';')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim().to_string())
}

fn set_pair(s: &str, key: &str, value: &str) -> String {
    let mut out: String = s
        .split(';')
        .filter(|p| !p.trim().is_empty())
        .filter(|p| !p.split('=').next().unwrap_or("").trim().eq_ignore_ascii_case(key))
        .map(|p| format!("{};", p.trim()))
        .collect();
    out.push_str(&format!("{key}={value};"));
    out
}

/// Os testes que mexem nos ajustes reais do usuário não podem correr juntos.
#[cfg(test)]
pub static TEST: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn lista_de_preferencias_preserva_as_outras() {
        let s = "VRROptimizeEnable=1;SwapEffectUpgradeEnable=0;";
        assert_eq!(get_pair(s, "swapeffectupgradeenable").as_deref(), Some("0"));
        assert_eq!(set_pair(s, "SwapEffectUpgradeEnable", "1"), "VRROptimizeEnable=1;SwapEffectUpgradeEnable=1;");
        assert_eq!(set_pair("", "A", "1"), "A=1;");
    }

    #[test]
    fn liga_e_desfaz_ajustes_do_usuario() {
        let _one = TEST.lock();
        let rb = Rollback::load(&Paths::at(temp_dir("tweaks")));
        for t in [Tweak::GameMode, Tweak::DisableGameDvr, Tweak::WindowedOptimizations] {
            let before = t.is_on().unwrap();
            for c in t.changes(!before).unwrap() {
                rb.apply("optimizer", t.title(), c).unwrap();
            }
            assert_eq!(t.is_on().unwrap(), !before, "{t:?}");
            let (_, errs) = rb.revert_all(None);
            assert!(errs.is_empty(), "{errs:?}");
            assert_eq!(t.is_on().unwrap(), before, "{t:?}");
        }
    }

    #[test]
    fn interruptor_volta_ao_original_sem_empilhar() {
        let _one = TEST.lock();
        let rb = Rollback::load(&Paths::at(temp_dir("tweaks-set")));
        let t = Tweak::DisableGameDvr;
        let before = t.is_on().unwrap();
        assert_eq!(t.set(&rb, "optimizer", before).unwrap(), 0);
        assert!(t.set(&rb, "optimizer", !before).unwrap() > 0);
        assert_eq!((t.is_on().unwrap(), t.active(&rb).is_empty()), (!before, false));
        t.set(&rb, "optimizer", before).unwrap();
        assert_eq!((t.is_on().unwrap(), rb.active_count()), (before, 0));
    }
}
