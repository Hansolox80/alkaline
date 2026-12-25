//! Speed of the video memory, with a small shader that reads all of it, as a language model does at each token. Copying
//! one block over another, which is simpler, gives less than half of the real speed on some cards.

use crate::core::win::system_dll;
use crate::core::{ApiError, Res};
use crate::i18n::{msg, Key};
use libloading::os::windows::{Library, Symbol};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::{s, Interface, HRESULT, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D11_SRV_DIMENSION_BUFFEREX, D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP,
    D3D_FEATURE_LEVEL,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_TYPELESS;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter1;

const SHADER: &str = include_str!("vram.hlsl");
/// What each group of the shader reads, in bytes.
pub const GROUP: u32 = 64 << 10;

type CreateDevice = unsafe extern "system" fn(
    *mut c_void,
    D3D_DRIVER_TYPE,
    HMODULE,
    u32,
    *const D3D_FEATURE_LEVEL,
    u32,
    u32,
    *mut Option<ID3D11Device>,
    *mut D3D_FEATURE_LEVEL,
    *mut Option<ID3D11DeviceContext>,
) -> HRESULT;

type Compile = unsafe extern "system" fn(
    *const c_void,
    usize,
    PCSTR,
    *const c_void,
    *mut c_void,
    PCSTR,
    PCSTR,
    u32,
    u32,
    *mut Option<ID3DBlob>,
    *mut Option<ID3DBlob>,
) -> HRESULT;

/// Direct3D on one card. It's loaded only for the test: the app doesn't spend memory on it the rest of the time.
pub struct Device {
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    // The fields go away in this order, and the library has to be the last one.
    _lib: Library,
}

/// `None` = the software card of Windows.
pub fn device(card: Option<&IDXGIAdapter1>) -> Res<Device> {
    let lib = system_dll("d3d11.dll").ok_or_else(|| ApiError::unsupported(msg::ai_no_d3d11()))?;
    let kind = if card.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_WARP };
    let (mut dev, mut ctx) = (None, None);
    unsafe {
        let create: Symbol<CreateDevice> =
            lib.get(b"D3D11CreateDevice\0").map_err(|e| ApiError::unsupported(e.to_string()))?;
        create(
            card.map_or(std::ptr::null_mut(), Interface::as_raw),
            kind,
            HMODULE::default(),
            0,
            std::ptr::null(),
            0,
            D3D11_SDK_VERSION,
            &mut dev,
            std::ptr::null_mut(),
            &mut ctx,
        )
        .ok()
        .map_err(|e| ApiError::from(e).context(Key::ai_refused))?;
    }
    let refused = || ApiError::new(msg::ai_refused_end());
    Ok(Device { dev: dev.ok_or_else(refused)?, ctx: ctx.ok_or_else(refused)?, _lib: lib })
}

/// A block of video memory and the shader that reads it.
pub struct Reader {
    ctx: ID3D11DeviceContext,
    shader: ID3D11ComputeShader,
    #[cfg(test)]
    block: ID3D11Buffer,
    #[cfg(test)]
    target: ID3D11Buffer,
    from: ID3D11ShaderResourceView,
    to: ID3D11UnorderedAccessView,
    groups: u32,
}

impl Reader {
    /// `size` in bytes, a multiple of [`GROUP`].
    pub fn new(d: &Device, size: u32) -> Res<Self> {
        let refused = || ApiError::new(msg::ai_refused_end());
        // It comes with Windows since 8.1.
        let lib = system_dll("d3dcompiler_47.dll").ok_or_else(refused)?;
        let (block, target) = (buffer(&d.dev, size)?, buffer(&d.dev, 16)?);
        let groups = size / GROUP;
        unsafe {
            let compile: Symbol<Compile> =
                lib.get(b"D3DCompile\0").map_err(|e| ApiError::unsupported(e.to_string()))?;
            let make = |entry: PCSTR| -> Res<ID3D11ComputeShader> {
                let (mut code, mut said, mut shader) = (None::<ID3DBlob>, None::<ID3DBlob>, None);
                let (text, len) = (SHADER.as_ptr().cast(), SHADER.len());
                let null = std::ptr::null_mut();
                let r = compile(text, len, PCSTR::null(), null, null, entry, s!("cs_5_0"), 0, 0, &mut code, &mut said);
                let bytes =
                    |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize());
                let code = code.filter(|_| r.is_ok()).ok_or_else(|| {
                    ApiError::new(said.map_or_else(|| r.message(), |b| String::from_utf8_lossy(bytes(&b)).into_owned()))
                })?;
                d.dev.CreateComputeShader(bytes(&code), None, Some(&mut shader))?;
                shader.ok_or_else(refused)
            };
            let (fill, shader) = (make(s!("fill"))?, make(s!("read_all"))?);
            let write = |b: &ID3D11Buffer, size: u32| -> Res<ID3D11UnorderedAccessView> {
                let all = D3D11_BUFFER_UAV {
                    NumElements: size / 4,
                    Flags: D3D11_BUFFER_UAV_FLAG_RAW.0 as u32,
                    ..Default::default()
                };
                let desc = D3D11_UNORDERED_ACCESS_VIEW_DESC {
                    Format: DXGI_FORMAT_R32_TYPELESS,
                    ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
                    Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 { Buffer: all },
                };
                let mut v = None;
                d.dev.CreateUnorderedAccessView(b, Some(&desc), Some(&mut v))?;
                v.ok_or_else(refused)
            };
            let all = D3D11_BUFFEREX_SRV {
                NumElements: size / 4,
                Flags: D3D11_BUFFEREX_SRV_FLAG_RAW.0 as u32,
                ..Default::default()
            };
            let desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R32_TYPELESS,
                ViewDimension: D3D11_SRV_DIMENSION_BUFFEREX,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { BufferEx: all },
            };
            let mut from = None;
            d.dev.CreateShaderResourceView(&block, Some(&desc), Some(&mut from))?;
            let r = Self {
                ctx: d.ctx.clone(),
                shader,
                from: from.ok_or_else(refused)?,
                to: write(&target, 16)?,
                groups,
                #[cfg(test)]
                block: block.clone(),
                #[cfg(test)]
                target,
            };
            d.ctx.CSSetShader(&fill, None);
            d.ctx.CSSetUnorderedAccessViews(0, 1, Some(&Some(write(&block, size)?)), None);
            d.ctx.Dispatch(groups, 1, 1);
            Ok(r)
        }
    }

    /// Asks the card to read everything once.
    pub fn pass(&self) {
        unsafe {
            // First the place of the results: while the block could still be written, it can't be read.
            self.ctx.CSSetUnorderedAccessViews(0, 1, Some(&Some(self.to.clone())), None);
            self.ctx.CSSetShaderResources(0, Some(&[Some(self.from.clone())]));
            self.ctx.CSSetShader(&self.shader, None);
            self.ctx.Dispatch(self.groups, 1, 1);
        }
    }
}

/// Counts the time that the card takes for some work. Its own clock leaves out the pauses between one piece of work and the
/// next, which would make a fast memory look slow.
pub struct Clock {
    ctx: ID3D11DeviceContext,
    span: ID3D11Query,
    from: ID3D11Query,
    to: ID3D11Query,
}

impl Clock {
    pub fn new(d: &Device) -> Res<Self> {
        let query = |kind| -> Res<ID3D11Query> {
            let mut q = None;
            unsafe { d.dev.CreateQuery(&D3D11_QUERY_DESC { Query: kind, MiscFlags: 0 }, Some(&mut q)) }
                .map_err(|e| ApiError::from(e).context(Key::ai_refused))?;
            q.ok_or_else(|| ApiError::new(msg::ai_refused_end()))
        };
        Ok(Self {
            ctx: d.ctx.clone(),
            span: query(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
            from: query(D3D11_QUERY_TIMESTAMP)?,
            to: query(D3D11_QUERY_TIMESTAMP)?,
        })
    }

    /// Waits for the work to end. Seconds on the clock of the card and on the one of the PC.
    pub fn time(&self, work: impl FnOnce()) -> Res<(f64, f64)> {
        let began = Instant::now();
        unsafe {
            self.ctx.Begin(&self.span);
            self.ctx.End(&self.from);
            work();
            self.ctx.End(&self.to);
            self.ctx.End(&self.span);
            self.ctx.Flush();
        }
        // The answer only arrives when everything before it is done. Until then, it stays at zero.
        let mut span = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
        while span.Frequency == 0 {
            self.ask(&self.span, &mut span)?;
            if began.elapsed() > Duration::from_secs(10) {
                return Err(ApiError::new(msg::ai_too_slow()));
            }
            if began.elapsed() > Duration::from_millis(2) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let wall = began.elapsed().as_secs_f64();
        let (mut from, mut to) = (0u64, 0u64);
        self.ask(&self.from, &mut from)?;
        self.ask(&self.to, &mut to)?;
        // The clock may stop or jump, when the card saves energy for example.
        let good = !span.Disjoint.as_bool() && from > 0 && to > from;
        Ok((if good { (to - from) as f64 / span.Frequency as f64 } else { wall }, wall))
    }

    fn ask<T>(&self, q: &ID3D11Query, to: &mut T) -> Res<()> {
        unsafe { self.ctx.GetData(q, Some(to as *mut T as *mut c_void), std::mem::size_of::<T>() as u32, 0) }
            .map_err(|e| ApiError::from(e).context(Key::ai_stopped))
    }
}

fn buffer(dev: &ID3D11Device, size: u32) -> Res<ID3D11Buffer> {
    let d = D3D11_BUFFER_DESC {
        ByteWidth: size,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_UNORDERED_ACCESS.0) as u32,
        MiscFlags: D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS.0 as u32,
        ..Default::default()
    };
    let mut b = None;
    unsafe { dev.CreateBuffer(&d, None, Some(&mut b))? };
    b.ok_or_else(|| ApiError::new(msg::ai_no_vram()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_back(d: &Device, from: &ID3D11Buffer) -> Vec<u32> {
        unsafe {
            let (mut desc, mut copy, mut open) = Default::default();
            from.GetDesc(&mut desc);
            (desc.Usage, desc.BindFlags, desc.MiscFlags) = (D3D11_USAGE_STAGING, 0, 0);
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            d.dev.CreateBuffer(&desc, None, Some(&mut copy)).unwrap();
            let copy = copy.unwrap();
            d.ctx.CopyResource(&copy, from);
            d.ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut open)).unwrap();
            let D3D11_MAPPED_SUBRESOURCE { pData, .. } = open;
            let words = std::slice::from_raw_parts(pData.cast::<u32>(), desc.ByteWidth as usize / 4).to_vec();
            d.ctx.Unmap(&copy, 0);
            words
        }
    }

    #[test]
    fn the_clock_of_the_card_counts_only_the_work() {
        let d = device(None).unwrap();
        let (r, c) = (Reader::new(&d, 64 * GROUP).unwrap(), Clock::new(&d).unwrap());
        // The best of a few: the software card shares the processor with the other tests. The first one also waits for what
        // was asked before.
        let of = |times: u32| {
            let all = (0..6).map(|_| c.time(|| (0..times).for_each(|_| r.pass())).unwrap());
            all.skip(1).fold(f64::MAX, |best, (card, wall)| {
                assert!(card > 0.0 && card < wall * 1.05, "{card} of the card in {wall} of the PC");
                best.min(card)
            })
        };
        let (little, much) = (of(2), of(20));
        assert!(much > little * 3.0, "{little} and {much}");
    }

    /// The software card of Windows runs the same shaders, so this doesn't depend on the hardware of the PC.
    #[test]
    fn the_shader_reads_everything() {
        let d = device(None).unwrap();
        let size = 4 * GROUP;
        let r = Reader::new(&d, size).unwrap();
        let words = |b: &ID3D11Buffer| read_back(&d, b);
        let block = words(&r.block);
        assert_eq!(block.len() as u32, size / 4);
        let different: std::collections::HashSet<_> = block.iter().collect();
        assert!(different.len() > block.len() * 9 / 10, "{} different numbers of {}", different.len(), block.len());

        r.pass();
        assert_eq!(words(&r.target), [0; 4], "nothing to tell with random numbers");
        // A thread finds the two numbers that make it speak only if it reads its 16 pieces, one in every 4 KB of its group.
        for (group, thread) in [(0, 0), (1, 17), (2, 200), (3, 255)] {
            let at = |piece: usize| ((group * 16 + piece) * 256 + thread) * 4;
            let of = |lane: usize| (0..15).fold(0, |all, piece| all ^ block[at(piece) + lane]);
            let key = [of(0) ^ 0x9E37_79B9, of(1) ^ 0x7F4A_7C15, of(2) ^ group as u32, of(3) ^ thread as u32];
            let left = at(15) as u32 * 4;
            let area = D3D11_BOX { left, right: left + 16, bottom: 1, back: 1, ..Default::default() };
            unsafe { d.ctx.UpdateSubresource(&r.block, 0, Some(&area), key.as_ptr().cast(), 0, 0) };
            r.pass();
            assert_eq!(words(&r.target), [0x9E37_79B9, 0x7F4A_7C15, group as u32, thread as u32]);
            unsafe { d.ctx.UpdateSubresource(&r.block, 0, Some(&area), block[at(15)..].as_ptr().cast(), 0, 0) };
        }
        assert_eq!(((3 * 16 + 15) * 256 + 255 + 1) * 16, size, "the last thread ends where the block ends");
    }
}
