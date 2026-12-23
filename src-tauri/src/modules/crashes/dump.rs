//! Leitura de minidumps do kernel (`C:\Windows\Minidump`), sem símbolos nem internet.
//!
//! O arquivo traz o código da falha, a lista de drivers carregados e a pilha da thread que caiu. Isso basta
//! para apontar os drivers envolvidos, como fazem as ferramentas clássicas de análise de tela azul.

use crate::core::win::read_pod;
use serde::Serialize;

const TRIAGE: usize = 0x2000;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DumpDriver {
    pub name: String,
    #[serde(skip)]
    pub base: u64,
    #[serde(skip)]
    pub size: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dump {
    pub code: u32,
    pub params: [u64; 4],
    /// Driver apontado pelo próprio Windows ou pelo endereço da falha.
    pub culprit: Option<String>,
    /// Drivers de terceiros encontrados na pilha, do mais próximo da falha ao mais distante.
    pub stack: Vec<String>,
}

pub fn parse(b: &[u8]) -> Option<Dump> {
    if b.get(..8)? != b"PAGEDU64" {
        return None;
    }
    let code: u32 = read_pod(b, 0x38)?;
    let params: [u64; 4] = read_pod(b, 0x40)?;
    let mut d = Dump { code, params, culprit: None, stack: vec![] };
    // Só o minidump (tipo 4) tem a seção de triagem; os demais já entregam o código da falha.
    let u = |off: usize| read_pod::<u32>(b, TRIAGE + off).map(|v| v as usize);
    let (Some(list), Some(count), Some(pool), Some(pool_size)) = (u(0x30), u(0x34), u(0x38), u(0x3C)) else {
        return Some(d);
    };
    let drivers = drivers(b, list, count, pool, pool_size);
    if drivers.is_empty() {
        return Some(d);
    }
    let find = |a: u64| drivers.iter().find(|x| a >= x.base && a < x.base + x.size as u64);
    d.culprit = u(0x40)
        .filter(|o| *o != 0 && *o < b.len())
        .and_then(|o| pool_string(b, o))
        .filter(|n| n.contains('.'))
        .or_else(|| {
            // Endereço da instrução ou da estrutura que o código da falha coloca nos parâmetros.
            fault_params(code).iter().filter_map(|i| find(params[*i])).map(|m| m.name.clone()).find(|n| !is_kernel(n))
        });
    if let (Some(at), Some(size)) = (u(0x28), u(0x2C)) {
        let end = at.saturating_add(size.min(1 << 20)).min(b.len());
        for i in (at..end.saturating_sub(7)).step_by(8) {
            if let Some(m) = read_pod::<u64>(b, i).and_then(find) {
                if !is_kernel(&m.name) && !d.stack.contains(&m.name) {
                    d.stack.push(m.name.clone());
                }
            }
        }
    }
    Some(d)
}

/// Índices dos parâmetros que carregam um endereço de código ou de driver em cada falha.
fn fault_params(code: u32) -> &'static [usize] {
    match code {
        0x0A | 0xD1 | 0xC4 | 0xC9 => &[3],
        0x50 => &[2],
        0x1E | 0x3B | 0x7E | 0x8E | 0x116 | 0x117 | 0x119 | 0x1000007E => &[1],
        0x9F => &[3, 2],
        0xEA => &[2],
        _ => &[],
    }
}

/// Componentes centrais do Windows aparecem em toda pilha e raramente são a causa.
pub fn is_kernel(n: &str) -> bool {
    const CORE: &[&str] = &[
        "ntoskrnl",
        "ntkrnlmp",
        "ntkrnlpa",
        "hal.",
        "kdcom",
        "win32k",
        "fltmgr",
        "ci.dll",
        "cng.",
        "clfs",
        "tm.sys",
        "wdf01000",
        "wdfldr",
        "watchdog",
        "bootvid",
        "pshed",
        "ntfs.",
        "storport",
        "volmgr",
        "partmgr",
        "werkernel",
    ];
    let n = n.to_lowercase();
    CORE.iter().any(|c| n.starts_with(c))
}

fn drivers(b: &[u8], list: usize, count: usize, pool: usize, pool_size: usize) -> Vec<DumpDriver> {
    if count == 0 || count > 2000 || list == 0 {
        return vec![];
    }
    // O tamanho de cada entrada mudou entre versões do Windows: fica o que faz todas as entradas terem sentido.
    let read = |stride: usize| -> Vec<DumpDriver> {
        (0..count)
            .filter_map(|i| {
                let e = list + i * stride;
                let name_at = read_pod::<u32>(b, e)? as usize;
                let base = read_pod::<u64>(b, e + 8 + 0x30)?;
                let size = read_pod::<u32>(b, e + 8 + 0x40)?;
                let sane = name_at >= pool
                    && name_at < pool.saturating_add(pool_size)
                    && base >> 47 == 0x1_FFFF
                    && size > 0
                    && size < 1 << 30;
                Some(DumpDriver { name: pool_string(b, name_at).filter(|_| sane)?, base, size })
            })
            .collect()
    };
    [0x90, 0xA8, 0xA0, 0x98, 0xB0]
        .into_iter()
        .map(read)
        .max_by_key(Vec::len)
        .filter(|v| v.len() * 10 >= count * 9)
        .unwrap_or_default()
}

/// `DUMP_STRING`: tamanho em caracteres (u32) seguido do texto UTF-16.
fn pool_string(b: &[u8], at: usize) -> Option<String> {
    let len = read_pod::<u32>(b, at)? as usize;
    if len == 0 || len > 260 {
        return None;
    }
    let raw = b.get(at + 4..at + 4 + len * 2)?;
    let s: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let s = String::from_utf16(&s).ok()?;
    let name = s.rsplit('\\').next()?.trim_end_matches('\0').to_string();
    (!name.is_empty() && name.chars().all(|c| !c.is_control())).then_some(name)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Monta um minidump mínimo com a lista de drivers e uma pilha.
    pub fn fake(code: u32, params: [u64; 4], stride: usize, drivers: &[(&str, u64)], stack: &[u64]) -> Vec<u8> {
        let mut b = vec![0u8; 0x2000 + 0x200];
        b[..8].copy_from_slice(b"PAGEDU64");
        let put = |b: &mut Vec<u8>, at: usize, d: &[u8]| {
            if b.len() < at + d.len() {
                b.resize(at + d.len(), 0);
            }
            b[at..at + d.len()].copy_from_slice(d);
        };
        put(&mut b, 0x38, &code.to_le_bytes());
        for (i, p) in params.iter().enumerate() {
            put(&mut b, 0x40 + i * 8, &p.to_le_bytes());
        }
        let list = 0x2200;
        let pool = list + drivers.len() * stride;
        let mut at = pool;
        for (i, (n, base)) in drivers.iter().enumerate() {
            let e = list + i * stride;
            put(&mut b, e, &(at as u32).to_le_bytes());
            put(&mut b, e + 0x38, &base.to_le_bytes());
            put(&mut b, e + 0x48, &0x1_0000u32.to_le_bytes());
            let w: Vec<u16> = n.encode_utf16().collect();
            put(&mut b, at, &(w.len() as u32).to_le_bytes());
            let raw: Vec<u8> = w.iter().flat_map(|c| c.to_le_bytes()).collect();
            put(&mut b, at + 4, &raw);
            at += 4 + raw.len() + 2;
        }
        let pool_size = at - pool;
        let sp = at.next_multiple_of(8);
        for (i, a) in stack.iter().enumerate() {
            put(&mut b, sp + i * 8, &a.to_le_bytes());
        }
        for (off, v) in
            [(0x28, sp), (0x2C, stack.len() * 8), (0x30, list), (0x34, drivers.len()), (0x38, pool), (0x3C, pool_size)]
        {
            put(&mut b, TRIAGE + off, &(v as u32).to_le_bytes());
        }
        b
    }

    const NT: u64 = 0xFFFF_F800_1000_0000;
    const NV: u64 = 0xFFFF_F800_2000_0000;
    const NET: u64 = 0xFFFF_F800_3000_0000;

    #[test]
    fn aponta_driver_pelo_parametro_e_pela_pilha() {
        let list = [("ntoskrnl.exe", NT), ("nvlddmkm.sys", NV), ("Netwtw10.sys", NET)];
        for stride in [0x90, 0xA8] {
            let b = fake(0xD1, [8, 2, 0, NV + 0x123], stride, &list, &[NT + 5, 0, NET + 9, NV + 0x123, NET + 1]);
            let d = parse(&b).unwrap();
            assert_eq!(d.code, 0xD1);
            assert_eq!(d.culprit.as_deref(), Some("nvlddmkm.sys"));
            assert_eq!(d.stack, vec!["Netwtw10.sys", "nvlddmkm.sys"]);
        }
    }

    #[test]
    fn nucleo_do_windows_nao_vira_culpado() {
        let b = fake(0x0A, [0, 2, 0, NT + 0x10], 0x90, &[("ntoskrnl.exe", NT)], &[NT + 1]);
        let d = parse(&b).unwrap();
        assert_eq!((d.culprit, d.stack.len()), (None, 0));
    }

    #[test]
    fn arquivo_truncado_ou_de_outro_tipo() {
        assert!(parse(b"MDMP").is_none());
        assert!(parse(b"PAGEDU64").is_none());
        let mut b = fake(0x133, [1, 2, 3, 4], 0x90, &[("a.sys", NV)], &[]);
        b.truncate(0x1000);
        assert_eq!(parse(&b).unwrap().code, 0x133);
    }
}
