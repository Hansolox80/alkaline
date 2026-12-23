//! Disco: leitura e gravação sequenciais e aleatórias, sem passar pelo cache do Windows.

use super::memory::{splitmix, Buf};
use crate::core::sys::storage;
use crate::core::win::{qpc, qpc_freq, wide, Handle};
use crate::core::{ApiError, Res};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{
    CancelIoEx, CreateIoCompletionPort, GetQueuedCompletionStatusEx, OVERLAPPED, OVERLAPPED_ENTRY,
};

const MB: u64 = 1 << 20;
pub const GB: u64 = 1 << 30;
/// Espaço que sempre sobra no disco depois do teste.
const KEEP: u64 = 2 * GB;
const FOLDER: &str = "~alkaline-bench";

/// Pasta de trabalho no disco escolhido, apagada ao terminar.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(drive: &str, need: u64) -> Res<Self> {
        let v = storage::volumes()
            .into_iter()
            .find(|v| v.letter.eq_ignore_ascii_case(drive) && matches!(v.kind, "fixed" | "removable"))
            .ok_or_else(|| ApiError::invalid(format!("A unidade {drive} não pode ser testada.")))?;
        if v.free < need + KEEP {
            let total = format!("{:.1}", (need + KEEP) as f64 / GB as f64).replace('.', ",");
            return Err(ApiError::new(format!(
                "O teste precisa de {total} GB livres em {drive}, contando uma folga de 2 GB."
            )));
        }
        // A raiz do disco do sistema só aceita gravação de administradores.
        let temp = std::env::temp_dir();
        let same = temp.to_string_lossy().get(..2).is_some_and(|t| t.eq_ignore_ascii_case(drive));
        let base = if same { temp } else { PathBuf::from(format!("{}\\", v.letter)) };
        let dir = base.join(FOLDER);
        // Sobra de um teste interrompido por queda de energia.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)
            .map_err(|_| ApiError::new(format!("O Windows não deixou criar arquivos em {drive}.")))?;
        Ok(Self(dir))
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Abre um arquivo direto no disco. Endereços, posições e tamanhos precisam ser múltiplos de 4 KB.
pub fn open_raw(path: &Path, write: bool, overlapped: bool) -> Res<Handle> {
    let name = wide(&path.to_string_lossy());
    let (access, create) =
        if write { (GENERIC_READ.0 | GENERIC_WRITE.0, CREATE_ALWAYS) } else { (GENERIC_READ.0, OPEN_EXISTING) };
    let mut flags = FILE_FLAG_NO_BUFFERING;
    if write {
        flags |= FILE_FLAG_WRITE_THROUGH;
    }
    if overlapped {
        // Se o app for encerrado à força, o Windows apaga o arquivo.
        flags |= FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE;
    }
    let h = unsafe {
        CreateFileW(PCWSTR(name.as_ptr()), access, FILE_SHARE_READ | FILE_SHARE_DELETE, None, create, flags, None)
    };
    Ok(Handle(h.map_err(|e| ApiError::from(e).context("Não foi possível abrir o arquivo de teste"))?))
}

fn at(offset: u64) -> OVERLAPPED {
    let mut ov = OVERLAPPED::default();
    ov.Anonymous.Anonymous.Offset = offset as u32;
    ov.Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
    ov
}

/// Leitura síncrona em uma posição, para arquivos abertos sem `overlapped`.
pub fn read_at(h: &Handle, offset: u64, out: &mut [u8]) -> Res<usize> {
    let (mut n, mut ov) = (0, at(offset));
    unsafe { ReadFile(h.0, Some(out), Some(&mut n), Some(&mut ov)) }
        .map_err(|e| ApiError::from(e).context("Falha ao ler o arquivo de teste"))?;
    Ok(n as usize)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Test {
    pub id: &'static str,
    pub label: &'static str,
    pub block: usize,
    pub queue: usize,
    pub random: bool,
    pub write: bool,
}

const fn test(id: &'static str, label: &'static str, block: usize, queue: usize, write: bool) -> Test {
    Test { id, label, block, queue, random: block == 4096, write }
}

pub const TESTS: [Test; 8] = [
    test("seq8.read", "Sequencial 1 MB, fila 8: leitura", 1 << 20, 8, false),
    test("seq8.write", "Sequencial 1 MB, fila 8: gravação", 1 << 20, 8, true),
    test("seq1.read", "Sequencial 1 MB, fila 1: leitura", 1 << 20, 1, false),
    test("seq1.write", "Sequencial 1 MB, fila 1: gravação", 1 << 20, 1, true),
    test("rnd32.read", "Aleatório 4 KB, fila 32: leitura", 4096, 32, false),
    test("rnd32.write", "Aleatório 4 KB, fila 32: gravação", 4096, 32, true),
    test("rnd1.read", "Aleatório 4 KB, fila 1: leitura", 4096, 1, false),
    test("rnd1.write", "Aleatório 4 KB, fila 1: gravação", 4096, 1, true),
];

pub struct Speed {
    /// MB/s, com 1 MB = 1.000.000 de bytes, como nas embalagens.
    pub mbps: f64,
    /// Tempo médio e do percentil 99 de cada operação, em microssegundos.
    pub avg_us: f64,
    pub p99_us: f64,
}

/// Um pedido de leitura ou gravação em andamento.
#[repr(C)]
struct Slot {
    ov: OVERLAPPED,
    buf: Buf,
    start: i64,
}

/// Arquivo de teste com conteúdo que o disco não consegue compactar.
pub struct Target {
    file: Handle,
    port: Handle,
    size: u64,
}

const BUCKETS: usize = 100_000;

impl Target {
    /// Cria e preenche o arquivo. `on` recebe o andamento e cancela ao devolver `false`.
    pub fn create(path: &Path, size: u64, on: &mut dyn FnMut(f64) -> bool) -> Res<Option<Self>> {
        let file = open_raw(path, true, true)?;
        let port = unsafe {
            Handle(
                CreateIoCompletionPort(file.0, None, 0, 1)
                    .map_err(|e| ApiError::from(e).context("Falha ao preparar o teste de disco"))?,
            )
        };
        let end = FILE_END_OF_FILE_INFO { EndOfFile: size as i64 };
        unsafe {
            SetFileInformationByHandle(
                file.0,
                FileEndOfFileInfo,
                &end as *const _ as *const _,
                std::mem::size_of_val(&end) as u32,
            )
        }
        .map_err(|e| ApiError::from(e).context("O disco não aceitou o arquivo de teste"))?;
        let me = Self { file, port, size };
        let fill = Test { id: "fill", label: "", block: 1 << 20, queue: 4, random: false, write: true };
        let mut go = true;
        me.run(&fill, size, Duration::MAX, &mut |_, p| {
            go = on(p);
            go
        })?;
        Ok(go.then_some(me))
    }

    fn submit(&self, s: &mut Slot, write: bool, offset: u64) -> Res<()> {
        s.ov = at(offset);
        s.start = qpc();
        let ov = Some(&mut s.ov as *mut _);
        // SAFETY: o pedido e a memória continuam vivos até a conclusão, garantida por `run`.
        let r = unsafe {
            if write {
                WriteFile(self.file.0, Some(s.buf.bytes()), None, ov)
            } else {
                ReadFile(self.file.0, Some(s.buf.bytes_mut()), None, ov)
            }
        };
        match r {
            Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => {
                Err(ApiError::from(e).context("Falha no teste de disco"))
            }
            _ => Ok(()),
        }
    }

    /// Mantém `queue` pedidos em andamento até gastar o tempo ou os bytes combinados.
    pub fn run(&self, t: &Test, budget: u64, limit: Duration, on: &mut dyn FnMut(f64, f64) -> bool) -> Res<Speed> {
        let mut seed = 0xD15C ^ t.block as u64 ^ t.queue as u64;
        let mut slots: Vec<Box<Slot>> = (0..t.queue)
            .map(|_| {
                let mut buf = Buf::new(t.block);
                buf.bytes_mut().chunks_exact_mut(8).for_each(|c| c.copy_from_slice(&splitmix(&mut seed).to_le_bytes()));
                Box::new(Slot { ov: OVERLAPPED::default(), buf, start: 0 })
            })
            .collect();
        let blocks = self.size / t.block as u64;
        let mut next = 0u64;
        let mut offset = || {
            let i = if t.random { splitmix(&mut seed) % blocks } else { next % blocks };
            next += 1;
            i * t.block as u64
        };
        let mut hist = vec![0u32; BUCKETS];
        let (mut issued, mut done, mut flying, mut ticks) = (0u64, 0u64, 0usize, 0i64);
        let freq = qpc_freq() as f64;
        let start = Instant::now();
        let mut error = None;
        for s in &mut slots {
            if issued >= budget {
                break;
            }
            match self.submit(s, t.write, offset()) {
                Ok(()) => (issued, flying) = (issued + t.block as u64, flying + 1),
                Err(e) => {
                    error = Some(e);
                    break;
                }
            }
        }
        let mut told = Instant::now();
        let mut go = true;
        let mut ready = [OVERLAPPED_ENTRY::default(); 32];
        // Só sai com nenhum pedido em andamento: o disco ainda escreveria na memória devolvida.
        while flying > 0 {
            let mut n = 0;
            if unsafe { GetQueuedCompletionStatusEx(self.port.0, &mut ready, &mut n, 5000, false) }.is_err() {
                if error.is_none() {
                    error = Some(ApiError::new("O disco parou de responder durante o teste."));
                    unsafe { _ = CancelIoEx(self.file.0, None) };
                }
                if start.elapsed() > limit.saturating_add(Duration::from_secs(120)) {
                    // Melhor perder a memória do que liberá-la com o disco ainda usando.
                    std::mem::forget(slots);
                    break;
                }
                continue;
            }
            let now = qpc();
            for e in &ready[..n as usize] {
                flying -= 1;
                // SAFETY: todo pedido foi enviado a partir de um `Slot`, cujo primeiro campo é o OVERLAPPED.
                let s = unsafe { &mut *(e.lpOverlapped as *mut Slot) };
                if s.ov.Internal != 0 || e.dwNumberOfBytesTransferred as usize != t.block {
                    error.get_or_insert_with(|| ApiError::new("O disco devolveu um erro durante o teste."));
                    continue;
                }
                let dt = now - s.start;
                ticks += dt;
                hist[((dt as f64 / freq * 1e6) as usize).min(BUCKETS - 1)] += 1;
                done += t.block as u64;
                if go && error.is_none() && issued < budget && start.elapsed() < limit {
                    match self.submit(s, t.write, offset()) {
                        Ok(()) => (issued, flying) = (issued + t.block as u64, flying + 1),
                        Err(e) => error = Some(e),
                    }
                }
            }
            if told.elapsed() > Duration::from_millis(150) {
                told = Instant::now();
                let secs = start.elapsed();
                let p = (secs.as_secs_f64() / limit.as_secs_f64()).max(done as f64 / budget as f64);
                go &= on(done as f64 / secs.as_secs_f64() / 1e6, p.min(1.0));
            }
        }
        if t.write && error.is_none() {
            // O que ainda estiver no cache do próprio disco entra na conta.
            unsafe { _ = FlushFileBuffers(self.file.0) };
        }
        if let Some(e) = error {
            return Err(e);
        }
        let secs = start.elapsed().as_secs_f64();
        let ops = (done / t.block as u64).max(1);
        let mut left = ops / 100;
        let p99 = hist.iter().rposition(|n| {
            let over = *n as u64 > left;
            left = left.saturating_sub(*n as u64);
            over
        });
        on(done as f64 / secs / 1e6, 1.0);
        Ok(Speed {
            mbps: done as f64 / secs / 1e6,
            avg_us: ticks as f64 / freq * 1e6 / ops as f64,
            p99_us: p99.unwrap_or(0) as f64,
        })
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        debug_assert!(self.file.0 != INVALID_HANDLE_VALUE);
    }
}

/// Bytes máximos de cada teste: o bastante para medir, sem gastar o SSD à toa.
pub fn budget(t: &Test, size: u64) -> u64 {
    match (t.random, t.write) {
        (false, false) => (4 * GB).max(size),
        (false, true) => GB.max(size),
        (true, false) => 2 * GB,
        (true, true) => 512 * MB,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_e_grava_sem_cache_e_apaga_tudo() {
        let dir;
        {
            let s = Scratch::new(&std::env::var("SystemDrive").unwrap(), 32 * MB).unwrap();
            dir = s.0.clone();
            let mut seen = 0.0;
            let t = Target::create(&s.path("disco.bin"), 16 * MB, &mut |p| {
                seen = p;
                true
            })
            .unwrap()
            .unwrap();
            assert_eq!(seen, 1.0);
            for test in &TESTS {
                let r = t.run(test, 8 * MB, Duration::from_millis(400), &mut |_, _| true).unwrap();
                assert!(r.mbps > 0.0 && r.avg_us > 0.0 && r.p99_us >= 0.0, "{}", test.id);
            }
        }
        assert!(!dir.exists());
    }

    #[test]
    fn unidade_invalida() {
        assert!(Scratch::new("?:", 1).is_err());
        let e = Scratch::new(&std::env::var("SystemDrive").unwrap(), 1 << 60).err().unwrap();
        assert!(e.message.contains("GB livres"), "{}", e.message);
    }
}
