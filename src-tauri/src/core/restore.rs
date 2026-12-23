//! Pontos de Restauração do Windows, criados pela classe WMI `SystemRestore` (Admin).

use super::reg::{self, Hive, RegValue};
use super::rollback::Change;
use super::wmi::{Arg, RowExt, Wmi};
use super::{ApiError, Ctx, Res};
use serde::Serialize;
use std::time::Duration;

const NS: &str = r"ROOT\DEFAULT";
const CLASS: &str = "SystemRestore";
const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore";
/// Por padrão o Windows ignora em silêncio pedidos com menos de 24 h entre si.
const FREQUENCY: &str = "SystemRestorePointCreationFrequency";

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Point {
    pub id: u64,
    pub name: String,
    pub ts: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Points {
    /// Proteção do Sistema ligada; `None` quando o Windows não informa.
    pub enabled: Option<bool>,
    /// Do mais novo ao mais antigo.
    pub points: Vec<Point>,
}

pub fn list(ctx: &Ctx) -> Res<Points> {
    ctx.require_admin("Ver os pontos de restauração")?;
    // Conexão própria: criar um ponto demora e não pode segurar as outras consultas.
    let points = read(&Wmi::default())?;
    let enabled = match reg::read_u32(Hive::Hklm, KEY, "RPSessionInterval") {
        _ if !points.is_empty() => Some(true),
        Some(v) => Some(v != 0),
        None => None,
    };
    Ok(Points { enabled, points })
}

fn read(wmi: &Wmi) -> Res<Vec<Point>> {
    let mut v: Vec<Point> = wmi
        .query_t(NS, "SELECT SequenceNumber, Description, CreationTime FROM SystemRestore", Duration::from_secs(20))?
        .iter()
        .filter_map(|r| {
            Some(Point {
                id: r.int("SequenceNumber")?,
                name: r.text("Description").unwrap_or_default(),
                ts: r.text("CreationTime").and_then(|t| datetime(&t)),
            })
        })
        .collect();
    v.sort_by_key(|p| std::cmp::Reverse(p.id));
    Ok(v)
}

/// Cria um ponto e confirma que ele existe. Pode levar um minuto.
pub fn create(ctx: &Ctx, name: &str) -> Res<Point> {
    ctx.require_admin("Criar um ponto de restauração")?;
    let wmi = Wmi::default();
    let last = read(&wmi)?.first().map_or(0, |p| p.id);
    let name = if name.trim().is_empty() { "alkaline" } else { name.trim() };
    let now = Change::registry(Hive::Hklm, KEY, FREQUENCY, Some(RegValue::Dword(0)))?;
    let code = ctx.rollback.temporarily("app", "Permitir um ponto de restauração agora", now, || {
        let args = vec![
            ("Description", Arg::Str(name.chars().take(200).collect())),
            // MODIFY_SETTINGS e BEGIN_SYSTEM_CHANGE
            ("RestorePointType", Arg::U32(12)),
            ("EventType", Arg::U32(100)),
        ];
        wmi.exec_t(NS, CLASS, CLASS, "CreateRestorePoint", args, Duration::from_secs(180))
    })?;
    match code.int("ReturnValue") {
        Some(0) => {}
        // ERROR_SERVICE_DISABLED
        Some(1058) => return Err(off()),
        Some(c) => return Err(ApiError::new(format!("O Windows não criou o ponto de restauração (erro {c})."))),
        None => return Err(ApiError::new("O Windows não confirmou o ponto de restauração.")),
    }
    read(&wmi)?.into_iter().find(|p| p.id > last).ok_or_else(off)
}

fn off() -> ApiError {
    ApiError::unsupported("A Proteção do Sistema está desligada. Ligue-a para o disco do Windows e tente de novo.")
}

/// "20261223064513.123456-180" → ms desde 1970. O deslocamento vem em minutos.
fn datetime(s: &str) -> Option<u64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(4..6)?, n(6..8)?);
    let secs = n(8..10)? * 3600 + n(10..12)? * 60 + n(12..14)?;
    let offset = s.get(21..).and_then(|o| o.parse::<i64>().ok()).unwrap_or(0);
    // Dias desde 1970 pelo calendário gregoriano, com o ano começando em março.
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 719_468;
    u64::try_from((days * 86_400 + secs - offset * 60) * 1000).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::elevation;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn data_do_wmi() {
        assert_eq!(datetime("19700101000000.000000-000"), Some(0));
        assert_eq!(datetime("20200101000000.000000-000"), Some(1_577_836_800_000));
        // 09:00 em Brasília (−180 min) são 12:00 UTC.
        assert_eq!(datetime("20240229090000.000000-180"), Some(1_709_208_000_000));
        assert_eq!(datetime("lixo"), None);
    }

    #[test]
    fn falha_nao_deixa_alteracao_no_windows() {
        // Em um Windows de verdade com Admin, o pedido daria certo e criaria um ponto.
        if elevation::is_elevated() && read(&Wmi::default()).is_ok() {
            return;
        }
        let ctx = Ctx::new(Paths::at(temp_dir("restauracao")));
        let frequency = || reg::read_u32(Hive::Hklm, KEY, FREQUENCY);
        let before = frequency();
        assert!(create(&ctx, "teste").is_err());
        assert_eq!(ctx.rollback.active_count(), 0);
        assert_eq!(frequency(), before);
    }
}
