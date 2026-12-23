//! Programas que iniciam com o Windows. Desativar usa o mesmo mecanismo do Gerenciador de Tarefas: nada é apagado.

mod impact;
mod sources;

use crate::core::rollback::Change;
use crate::core::sys::tasks;
use crate::core::win::boot_time_ms;
use crate::core::{eventlog, ApiError, Ctx, Res};
use impact::Impact;
use serde::{Deserialize, Serialize};
use sources::Place;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    id: String,
    name: String,
    /// Fabricante gravado no arquivo ou autor da tarefa.
    publisher: Option<String>,
    command: String,
    /// Programa aberto, quando dá para identificar.
    path: Option<String>,
    /// O programa não existe mais: a entrada é resto de uma desinstalação.
    missing: bool,
    /// `run`, `folder`, `task` ou `app`
    source: &'static str,
    /// Vale para todos os usuários do PC.
    machine: bool,
    enabled: bool,
    needs_admin: bool,
    /// Alterado pelo alkaline e ainda não desfeito.
    changed: bool,
    impact: Option<Impact>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct List {
    items: Vec<Item>,
    boot: Option<Boot>,
    /// A medição de impacto fica em uma pasta que só o Administrador lê.
    impact_needs_admin: bool,
}

/// Última inicialização medida pelo próprio Windows.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Boot {
    ts: u64,
    total_ms: u64,
    /// Depois de a área de trabalho aparecer, até o PC ficar ocioso.
    after_desktop_ms: u64,
    /// É da vez em que o PC ligou agora. O Windows não mede todas e pode passar meses sem medir.
    current: bool,
}

pub fn list(ctx: &Arc<Ctx>, _: ()) -> Res<List> {
    let measured = impact::read();
    let active: Vec<String> = ctx.rollback.active_of("startup").into_iter().map(|e| e.target).collect();
    let mut items: Vec<Item> = sources::all()
        .into_iter()
        .map(|s| Item {
            changed: s.place.target().is_some_and(|t| active.contains(&t)),
            impact: s.path.as_ref().and_then(|p| impact::of(&measured, p)),
            enabled: s.enabled,
            needs_admin: s.place.needs_admin() && !ctx.elevated,
            id: s.place.id(),
            source: s.place.kind(),
            machine: s.place.machine(),
            name: s.name,
            publisher: s.publisher,
            command: s.command,
            path: s.path,
            missing: s.missing,
        })
        .collect();
    items.sort_by_key(|i| i.name.to_lowercase());
    Ok(List { items, boot: boot(), impact_needs_admin: !ctx.elevated })
}

fn boot() -> Option<Boot> {
    let l = eventlog::query("Microsoft-Windows-Diagnostics-Performance/Operational", "*[System[EventID=100]]", 1);
    let e = l.ok()?.into_iter().next()?;
    let n = |k: &str| e.data.get(k)?.parse::<u64>().ok();
    // A medição é gravada alguns minutos depois de ligar. A folga cobre acertos do relógio.
    let current = e.ts + 60_000 >= boot_time_ms();
    Some(Boot { ts: e.ts, total_ms: n("BootTime")?, after_desktop_ms: n("BootPostBootTime")?, current })
}

#[derive(Deserialize)]
pub struct SetArgs {
    id: String,
    on: bool,
}

/// Ativa ou desativa uma entrada, com registro para desfazer.
pub fn set(ctx: &Arc<Ctx>, a: SetArgs) -> Res<List> {
    let s = sources::all()
        .into_iter()
        .find(|s| s.place.id() == a.id)
        .ok_or_else(|| ApiError::invalid("Esta entrada não existe mais. Atualize a lista."))?;
    if s.place.needs_admin() {
        ctx.require_admin("Alterar esta entrada")?;
    }
    if s.enabled != a.on {
        let title = format!("{} {} com o Windows", s.name, if a.on { "inicia" } else { "não inicia" });
        put(ctx, &s.place, &title, a.on)?;
    }
    list(ctx, ())
}

fn put(ctx: &Ctx, place: &Place, title: &str, on: bool) -> Res<()> {
    let change = match place {
        Place::Task(path) => Change::task(path, on)?,
        _ => {
            let (hive, path, name) = place.switch().ok_or_else(|| ApiError::unsupported("Entrada sem interruptor"))?;
            let now = crate::core::reg::read(hive, &path, &name)?;
            Change::registry(hive, &path, &name, Some(place.value(on, now.as_ref())))?
        }
    };
    // Se era assim antes do alkaline, desfazer devolve o valor original exato.
    if let Some(old) = ctx.rollback.find_active(&change.target()) {
        if place.was_on(&old.change) == Some(on) {
            return ctx.rollback.revert(old.id);
        }
    }
    ctx.rollback.apply("startup", title, change)?;
    // A tarefa pode recusar em silêncio quando pertence a outro usuário.
    if let Place::Task(path) = place {
        if tasks::is_enabled(path)? != on {
            return Err(ApiError::new("O Windows não aceitou alterar esta tarefa."));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::reg::{self, Hive, RegValue};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    #[test]
    fn desativa_e_reativa_sem_apagar() {
        let ctx = Ctx::new(Paths::at(temp_dir("startup")));
        let name = "alkaline-teste";
        reg::write(Hive::Hkcu, RUN, name, &RegValue::Sz(r#""C:\windows\notepad.exe" /fundo"#.into())).unwrap();
        let find = |l: List| l.items.into_iter().find(|i| i.command.contains("/fundo")).unwrap();
        let i = find(list(&ctx, ()).unwrap());
        assert!(i.enabled && !i.changed && !i.missing && i.source == "run", "{i:?}");
        let i = find(set(&ctx, SetArgs { id: i.id, on: false }).unwrap());
        assert!(!i.enabled && i.changed);
        // A entrada continua no lugar, só marcada como desativada.
        assert!(reg::read_str(Hive::Hkcu, RUN, name).is_some());
        let i = find(set(&ctx, SetArgs { id: i.id, on: true }).unwrap());
        assert!(i.enabled && !i.changed);
        assert_eq!(ctx.rollback.active_count(), 0);
        reg::delete_value(Hive::Hkcu, RUN, name).unwrap();
        assert_eq!(set(&ctx, SetArgs { id: "run|x".into(), on: true }).unwrap_err().code, "invalid");
    }
}
