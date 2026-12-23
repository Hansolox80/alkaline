//! Fotografia de todos os processos em uma única chamada ao kernel, sem precisar abrir nenhum deles.

use super::win::read_pod;
use std::collections::HashMap;
use std::ffi::c_void;
use std::time::Instant;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Foundation::STATUS_INFO_LENGTH_MISMATCH;

const PROCESS_INFORMATION: i32 = 5;
/// Exige Admin e acrescenta os contadores reais de disco.
const FULL_PROCESS_INFORMATION: i32 = 148;
const HEADER: usize = 256;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    pub session: u32,
    /// Instante de criação em unidades de 100 ns. Junto com o PID, identifica o processo.
    pub created: u64,
    pub cpu_100ns: u64,
    /// Memória física usada só por este processo, como mostra o Gerenciador de Tarefas.
    pub memory: u64,
    /// Bytes lidos e gravados em arquivos, rede e dispositivos.
    pub io: [u64; 2],
    /// Bytes lidos e gravados de fato no disco. Só com Admin.
    pub disk: Option<[u64; 2]>,
}

pub fn list(elevated: bool) -> Vec<Proc> {
    if elevated {
        if let Some(b) = query(FULL_PROCESS_INFORMATION) {
            return parse(&b, true);
        }
    }
    query(PROCESS_INFORMATION).map(|b| parse(&b, false)).unwrap_or_default()
}

fn query(class: i32) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 1 << 20];
    for _ in 0..6 {
        let mut n = 0u32;
        let r = unsafe {
            NtQuerySystemInformation(
                SYSTEM_INFORMATION_CLASS(class),
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                &mut n,
            )
        };
        if r == STATUS_INFO_LENGTH_MISMATCH {
            // Folga para processos criados entre uma chamada e outra.
            buf.resize((n as usize).max(buf.len()) + (256 << 10), 0);
            continue;
        }
        return r.is_ok().then_some(buf);
    }
    None
}

fn parse(b: &[u8], full: bool) -> Vec<Proc> {
    let mut out = Vec::with_capacity(300);
    let mut o = 0usize;
    loop {
        let u32_at = |x: usize| read_pod::<u32>(b, o + x).unwrap_or(0);
        let u64_at = |x: usize| read_pod::<u64>(b, o + x).unwrap_or(0);
        if o + HEADER > b.len() {
            break;
        }
        let next = u32_at(0) as usize;
        let pid = u64_at(80) as u32;
        let len = read_pod::<u16>(b, o + 56).unwrap_or(0) as usize;
        // O nome fica no próprio buffer; o endereço é absoluto.
        let at = (u64_at(64) as usize).wrapping_sub(b.as_ptr() as usize);
        let name = b.get(at..at.wrapping_add(len)).filter(|_| len > 0).map(|n| {
            let w: Vec<u16> = n.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&w)
        });
        let disk = full.then(|| {
            // Cada thread ocupa 136 bytes nesta classe; os contadores de disco vêm logo depois.
            let e = HEADER + u32_at(4) as usize * 136;
            [u64_at(e), u64_at(e + 8)]
        });
        if pid != 0 {
            out.push(Proc {
                pid,
                parent: u64_at(88) as u32,
                name: name.unwrap_or_else(|| "System".into()),
                session: u32_at(100),
                created: u64_at(32),
                cpu_100ns: u64_at(40) + u64_at(48),
                memory: u64_at(8),
                io: [u64_at(232), u64_at(240)],
                disk,
            });
        }
        if next == 0 {
            break;
        }
        o += next;
    }
    out
}

/// Tempo de CPU de cada thread do programa: (id, unidades de 100 ns).
fn threads(b: &[u8], pid: u32) -> Vec<(u32, u64)> {
    /// SYSTEM_THREAD_INFORMATION
    const SIZE: usize = 80;
    let mut o = 0usize;
    while o + HEADER <= b.len() {
        let next = read_pod::<u32>(b, o).unwrap_or(0) as usize;
        if read_pod::<u64>(b, o + 80) == Some(pid as u64) {
            let n = read_pod::<u32>(b, o + 4).unwrap_or(0) as usize;
            let at = |i: usize, x: usize| read_pod::<u64>(b, o + HEADER + i * SIZE + x);
            return (0..n).map_while(|i| Some((at(i, 48)? as u32, at(i, 0)? + at(i, 8)?))).collect();
        }
        if next == 0 {
            break;
        }
        o += next;
    }
    vec![]
}

/// Acompanha a thread mais ocupada de um programa. Um jogo preso em uma única thread está no limite da CPU mesmo
/// que o Windows a reveze entre núcleos e nenhum deles pareça cheio.
#[derive(Default)]
pub struct ThreadSampler {
    pid: u32,
    prev: HashMap<u32, u64>,
    at: Option<Instant>,
}

impl ThreadSampler {
    /// Ocupação da thread mais ocupada, em % de um núcleo. `None` na primeira leitura de cada programa.
    pub fn sample(&mut self, pid: u32) -> Option<f64> {
        let now: HashMap<u32, u64> = threads(&query(PROCESS_INFORMATION)?, pid).into_iter().collect();
        let at = Instant::now();
        let dt = self.at.replace(at).map_or(0.0, |t| (at - t).as_secs_f64());
        let same = std::mem::replace(&mut self.pid, pid) == pid;
        let prev = std::mem::replace(&mut self.prev, now);
        if !same || dt < 0.05 {
            return None;
        }
        busiest(&prev, &self.prev, dt)
    }
}

fn busiest(prev: &HashMap<u32, u64>, now: &HashMap<u32, u64>, dt: f64) -> Option<f64> {
    now.iter()
        .filter_map(|(t, cpu)| Some(cpu.saturating_sub(*prev.get(t)?) as f64 / 1e7 / dt * 100.0))
        .max_by(f64::total_cmp)
        .map(|v| v.min(100.0))
}

#[derive(Clone, Debug)]
pub struct Usage {
    pub proc: Proc,
    /// % da CPU inteira.
    pub cpu: f64,
    /// Bytes/s lidos e gravados.
    pub read: f64,
    pub write: f64,
}

/// Transforma contadores acumulados em taxas por processo.
#[derive(Default)]
pub struct Sampler {
    prev: HashMap<(u32, u64), Proc>,
    at: Option<Instant>,
}

impl Sampler {
    /// Na primeira chamada as taxas são zero.
    pub fn sample(&mut self, elevated: bool) -> Vec<Usage> {
        let list = list(elevated);
        let now = Instant::now();
        let dt = self.at.replace(now).map_or(0.0, |t| (now - t).as_secs_f64());
        let cpus = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let out = rates(&self.prev, &list, dt, cpus);
        self.prev = list.into_iter().map(|p| ((p.pid, p.created), p)).collect();
        out
    }
}

fn rates(prev: &HashMap<(u32, u64), Proc>, list: &[Proc], dt: f64, cpus: f64) -> Vec<Usage> {
    list.iter()
        .map(|p| {
            let old = prev.get(&(p.pid, p.created)).filter(|_| dt > 0.05);
            let per_s = |f: &dyn Fn(&Proc) -> u64| old.map_or(0.0, |o| f(p).saturating_sub(f(o)) as f64 / dt);
            let bytes = |i: usize| move |p: &Proc| p.disk.unwrap_or(p.io)[i];
            Usage {
                cpu: (per_s(&|p| p.cpu_100ns) / 1e7 / cpus * 100.0).min(100.0),
                read: per_s(&bytes(0)),
                write: per_s(&bytes(1)),
                proc: p.clone(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encontra_o_proprio_processo() {
        let me = std::process::id();
        let l = list(false);
        let p = l.iter().find(|p| p.pid == me).expect("processo atual");
        assert!(p.name.to_lowercase().ends_with(".exe"), "{}", p.name);
        assert!(p.created > 0);
    }

    #[test]
    fn acha_a_thread_mais_ocupada() {
        // 0,9 s de CPU em 1 s
        let prev = HashMap::from([(1, 0), (2, 5_000_000)]);
        let now = HashMap::from([(1, 1_000_000), (2, 14_000_000), (3, 90_000_000)]);
        assert_eq!(busiest(&prev, &now, 1.0), Some(90.0));
        assert_eq!(busiest(&HashMap::new(), &now, 1.0), None);

        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s = stop.clone();
        let t = std::thread::spawn(move || while !s.load(std::sync::atomic::Ordering::Relaxed) {});
        let mut m = ThreadSampler::default();
        assert_eq!(m.sample(std::process::id()), None);
        // Os outros testes disputam os núcleos e a thread pode esperar a vez: basta ela aparecer com uso claro em uma das
        // leituras. A conta está conferida acima.
        let v = (0..10)
            .map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(400));
                m.sample(std::process::id()).unwrap()
            })
            .find(|v| *v > 2.0);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        t.join().unwrap();
        assert!(v.is_some());
    }

    #[test]
    fn calcula_taxas_e_ignora_pid_reaproveitado() {
        let p = |created, cpu, r| Proc { pid: 7, created, cpu_100ns: cpu, io: [r, 0], ..Default::default() };
        let prev = HashMap::from([((7, 1), p(1, 0, 1000))]);
        // 1 s de CPU em 1 s, com 4 núcleos = 25%
        let u = &rates(&prev, &[p(1, 10_000_000, 3000)], 1.0, 4.0)[0];
        assert_eq!((u.cpu, u.read), (25.0, 2000.0));
        assert_eq!(rates(&prev, &[p(2, 10_000_000, 3000)], 1.0, 4.0)[0].cpu, 0.0);
    }

    #[test]
    fn le_contadores_de_disco_apos_as_threads() {
        let mut b = vec![0u8; HEADER + 2 * 136 + 16];
        b[4..8].copy_from_slice(&2u32.to_le_bytes());
        b[80..88].copy_from_slice(&42u64.to_le_bytes());
        let e = HEADER + 272;
        b[e..e + 8].copy_from_slice(&500u64.to_le_bytes());
        b[e + 8..e + 16].copy_from_slice(&900u64.to_le_bytes());
        let p = &parse(&b, true)[0];
        assert_eq!((p.pid, p.disk), (42, Some([500, 900])));
        assert_eq!(parse(&b, false)[0].disk, None);
    }
}
