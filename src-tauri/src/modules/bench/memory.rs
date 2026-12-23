//! Memória: latência por ponteiros encadeados e velocidade de leitura, gravação e cópia.

use super::pool::Pool;
use crate::core::load::has_avx2;
use parking_lot::Mutex;
use std::alloc::{alloc_zeroed, dealloc, handle_alloc_error, Layout};
use std::arch::x86_64::*;
use std::time::{Duration, Instant};

const PAGE: usize = 4096;
/// Distância entre dois elos. Duas linhas de cache, para o pré-carregamento de linha vizinha não ajudar.
const STRIDE: usize = 128;
/// Os elos são sorteados dentro de janelas de 1 MB: o processador não adivinha o próximo endereço e o custo de
/// traduzir endereços virtuais quase não entra na conta.
const WINDOW: usize = 1 << 20;

/// Memória alinhada a uma página.
pub struct Buf {
    p: *mut u8,
    len: usize,
}

unsafe impl Send for Buf {}
unsafe impl Sync for Buf {}

impl Buf {
    pub fn new(len: usize) -> Self {
        let l = Self::layout(len);
        let p = unsafe { alloc_zeroed(l) };
        if p.is_null() {
            handle_alloc_error(l);
        }
        Self { p, len }
    }
    fn layout(len: usize) -> Layout {
        Layout::from_size_align(len.max(PAGE), PAGE).expect("tamanho válido")
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.p, self.len) }
    }
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.p, self.len) }
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        unsafe { dealloc(self.p, Self::layout(self.len)) };
    }
}

pub fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Encadeia as linhas dos primeiros `bytes` em um ciclo único que passa por todas.
fn link(buf: &Buf, bytes: usize, seed: &mut u64) {
    let n = bytes / STRIDE;
    let mut order: Vec<u32> = (0..n as u32).collect();
    for w in order.chunks_mut(WINDOW / STRIDE) {
        for i in (1..w.len()).rev() {
            w.swap(i, (splitmix(seed) % (i as u64 + 1)) as usize);
        }
    }
    let at = |i: u32| unsafe { buf.p.add(i as usize * STRIDE) as *mut usize };
    for (i, &a) in order.iter().enumerate() {
        // SAFETY: todo índice é menor que `bytes / STRIDE`.
        unsafe { *at(a) = at(order[(i + 1) % n]) as usize };
    }
}

/// Segue `loads` elos. Cada leitura só começa quando a anterior termina.
#[inline(never)]
unsafe fn chase(mut p: *const usize, loads: usize) -> *const usize {
    for _ in 0..loads / 16 {
        for _ in 0..16 {
            p = *p as *const usize;
        }
    }
    std::hint::black_box(p)
}

/// Tamanhos medidos, em bytes: dois por oitava, de 16 KB até `max`.
fn sizes(max: usize) -> Vec<usize> {
    (0..).flat_map(|i| [16usize << (10 + i), 24 << (10 + i)]).take_while(|s| *s <= max).collect()
}

/// Latência em nanossegundos para blocos cada vez maiores. Chama `on` a cada ponto e para se ele devolver `false`.
pub fn latency(max: usize, mut on: impl FnMut(usize, f64, f64) -> bool) {
    let buf = Buf::new(max);
    let mut seed = 0xA1CA_11E5;
    let mut guess = 1.5;
    // Tira o processador do repouso antes de medir.
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(80) {
        std::hint::spin_loop();
    }
    let all = sizes(max);
    for (i, &size) in all.iter().enumerate() {
        link(&buf, size, &mut seed);
        let nodes = size / STRIDE;
        let mut best = f64::MAX;
        // SAFETY: os elos formam um ciclo dentro de `buf`.
        unsafe {
            let mut p = buf.p as *const usize;
            if size <= 64 << 20 {
                p = chase(p, nodes.max(4096));
            }
            for _ in 0..5 {
                let loads = ((9e6 / guess) as usize).max(4096) / 16 * 16;
                let t = Instant::now();
                p = chase(p, loads);
                best = best.min(t.elapsed().as_nanos() as f64 / loads as f64);
            }
        }
        guess = best.max(0.3);
        if !on(size, best, (i + 1) as f64 / all.len() as f64) {
            return;
        }
    }
}

macro_rules! kernels {
    ($read:ident, $write:ident, $copy:ident, $feature:literal, $size:literal, $load:ident, $stream:ident, $or:ident, $zero:ident) => {
        #[target_feature(enable = $feature)]
        unsafe fn $read(p: *const u8, len: usize) -> u64 {
            let mut acc = [$zero(); 8];
            let mut i = 0;
            while i < len {
                for (k, a) in acc.iter_mut().enumerate() {
                    *a = $or(*a, $load(p.add(i + k * $size) as *const _));
                }
                i += 8 * $size;
            }
            let mut out = [0u64; 32];
            for (k, a) in acc.iter().enumerate() {
                std::ptr::copy_nonoverlapping(
                    a as *const _ as *const u64,
                    out.as_mut_ptr().add(k * $size / 8),
                    $size / 8,
                );
            }
            out.iter().fold(0, |x, y| x | y)
        }

        /// Gravação direta na RAM, sem ler antes a linha para o cache.
        #[target_feature(enable = $feature)]
        unsafe fn $write(p: *mut u8, len: usize) {
            let v = $zero();
            let mut i = 0;
            while i < len {
                for k in 0..8 {
                    $stream(p.add(i + k * $size) as *mut _, v);
                }
                i += 8 * $size;
            }
            _mm_sfence();
        }

        #[target_feature(enable = $feature)]
        unsafe fn $copy(from: *const u8, to: *mut u8, len: usize) {
            let mut i = 0;
            while i < len {
                for k in 0..8 {
                    $stream(to.add(i + k * $size) as *mut _, $load(from.add(i + k * $size) as *const _));
                }
                i += 8 * $size;
            }
            _mm_sfence();
        }
    };
}

kernels!(
    read_avx,
    write_avx,
    copy_avx,
    "avx2",
    32,
    _mm256_load_si256,
    _mm256_stream_si256,
    _mm256_or_si256,
    _mm256_setzero_si256
);
kernels!(read_sse, write_sse, copy_sse, "sse2", 16, _mm_load_si128, _mm_stream_si128, _mm_or_si128, _mm_setzero_si128);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Read,
    Write,
    Copy,
}

/// Velocidade em GB/s usando todas as threads e `total` bytes. A cópia conta os bytes lidos e os gravados.
pub fn bandwidth(pool: &Pool, total: usize, op: Op, cancelled: &dyn Fn() -> bool) -> f64 {
    // Cada metade serve de origem ou destino na cópia.
    let per = (total / pool.len()).next_multiple_of(2 * PAGE);
    let bufs: Vec<Mutex<Option<Buf>>> = (0..pool.len()).map(|_| Mutex::new(None)).collect();
    pool.run(&|i| {
        // Quem usa a memória é quem a toca primeiro.
        let mut b = Buf::new(per);
        b.bytes_mut().fill(1);
        *bufs[i].lock() = Some(b);
    });
    let avx = has_avx2();
    let start = Instant::now();
    let (mut best, mut n) = (0.0f64, 0);
    while (n < 6 || start.elapsed() < Duration::from_millis(700)) && !cancelled() {
        n += 1;
        let t = Instant::now();
        pool.run(&|i| {
            let g = bufs[i].lock();
            let b = g.as_ref().expect("memória reservada");
            // SAFETY: tamanhos múltiplos de 4 KB e alinhados; o suporte a AVX2 foi conferido.
            unsafe {
                match (op, avx) {
                    (Op::Read, true) => _ = std::hint::black_box(read_avx(b.p, per)),
                    (Op::Read, false) => _ = std::hint::black_box(read_sse(b.p, per)),
                    (Op::Write, true) => write_avx(b.p, per),
                    (Op::Write, false) => write_sse(b.p, per),
                    (Op::Copy, true) => copy_avx(b.p, b.p.add(per / 2), per / 2),
                    (Op::Copy, false) => copy_sse(b.p, b.p.add(per / 2), per / 2),
                }
            }
        });
        best = best.max((per * pool.len()) as f64 / t.elapsed().as_secs_f64() / 1e9);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_ciclo_passa_por_todos_os_elos() {
        let bytes = 3 << 19;
        let b = Buf::new(bytes);
        link(&b, bytes, &mut 5);
        let n = bytes / STRIDE;
        let start = b.p as *const usize;
        let mut p = start;
        for i in 1..=n {
            p = unsafe { *p as *const usize };
            assert_eq!(p == start, i == n, "voltou ao início no elo {i} de {n}");
        }
    }

    #[test]
    fn tamanhos_crescentes() {
        let s = sizes(1 << 20);
        assert_eq!(s[..4], [16 << 10, 24 << 10, 32 << 10, 48 << 10]);
        assert_eq!(*s.last().unwrap(), 1 << 20);
        assert!(s.is_sorted());
    }

    #[test]
    fn copia_igual_nas_duas_versoes() {
        let mut a = Buf::new(PAGE);
        a.bytes_mut().iter_mut().enumerate().for_each(|(i, v)| *v = (i * 7) as u8);
        let b = Buf::new(PAGE);
        unsafe { copy_sse(a.p, b.p, PAGE) };
        assert_eq!(a.bytes(), b.bytes());
        assert_ne!(unsafe { read_sse(a.p, PAGE) }, 0);
        if has_avx2() {
            let c = Buf::new(PAGE);
            unsafe { copy_avx(a.p, c.p, PAGE) };
            assert_eq!(a.bytes(), c.bytes());
            unsafe { write_avx(c.p, PAGE) };
            assert_eq!(unsafe { read_avx(c.p, PAGE) }, 0);
        }
    }

    #[test]
    fn mede_latencia_e_banda() {
        let mut got = vec![];
        latency(256 << 10, |s, ns, p| {
            got.push((s, ns, p));
            true
        });
        assert!(got.len() == 9 && got.iter().all(|g| g.1 > 0.1 && g.1 < 1000.0), "{got:?}");
        assert_eq!(got.last().unwrap().2, 1.0);
        let pool = Pool::new(2);
        for op in [Op::Read, Op::Write, Op::Copy] {
            let v = bandwidth(&pool, 16 << 20, op, &|| false);
            assert!(v > 0.1 && v < 5000.0, "{op:?} {v}");
        }
    }
}
