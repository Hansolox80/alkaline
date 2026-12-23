//! Imagens geradas pelo backend (benchmarks), entregues à interface como bytes, sem passar por JSON.

use parking_lot::Mutex;

struct Frame {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

static LAST: Mutex<Option<Frame>> = Mutex::new(None);

pub fn publish(width: u32, height: u32, rgba: Vec<u8>) {
    debug_assert_eq!(rgba.len(), (width * height * 4) as usize);
    *LAST.lock() = Some(Frame { width, height, rgba });
}

pub fn clear() {
    *LAST.lock() = None;
}

/// Largura e altura (u32, little-endian) seguidas dos pixels RGBA. Vazio quando não há imagem.
pub fn bytes() -> Vec<u8> {
    let f = LAST.lock();
    let Some(f) = f.as_ref() else { return vec![] };
    let mut out = Vec::with_capacity(f.rgba.len() + 8);
    out.extend(f.width.to_le_bytes());
    out.extend(f.height.to_le_bytes());
    out.extend(&f.rgba);
    out
}
