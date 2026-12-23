//! Programa de teste para conferir medições no PC real.
//!   cargo run --release --example quadros -- [FPS] [segundos]
//! Uma janela com ritmo de quadros conhecido, para o medidor de FPS. Um quadro a cada 50 demora quatro vezes mais, para
//! o 1% low também ter um valor conhecido. No fim, escreve em JSON o que entregou, calculado como o medidor calcula.
//!   cargo run --release --example quadros -- carga [segundos]
//! Ocupa por inteiro a placa com mais memória própria, sem janela, para conferir o limite de clock.

use alkaline_lib::core::frametimes::smoothness;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIFactory1, DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, PeekMessageW, RegisterClassW, SetForegroundWindow, MSG,
    PM_REMOVE, WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

const SLOW_EVERY: usize = 50;

unsafe extern "system" fn window(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

/// Espera precisa: dorme até perto da hora e gira no fim.
fn wait_until(t: Instant) {
    if let Some(d) = t.checked_duration_since(Instant::now()).and_then(|d| d.checked_sub(Duration::from_millis(2))) {
        std::thread::sleep(d);
    }
    while Instant::now() < t {
        std::hint::spin_loop();
    }
}

/// Reduz uma textura grande várias vezes seguidas: trabalho gráfico comum, do início ao fim do tempo pedido.
unsafe fn load(seconds: f64) -> Result<()> {
    let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
    let adapters = (0..).map_while(|i| factory.EnumAdapters1(i).ok());
    let memory = |a: &IDXGIAdapter1| a.GetDesc1().map_or(0, |d| d.DedicatedVideoMemory);
    let adapter = adapters.max_by_key(memory).map(|a| a.cast::<IDXGIAdapter>()).transpose()?;
    let (mut device, mut gpu) = (None, None);
    D3D11CreateDevice(
        adapter.as_ref(),
        D3D_DRIVER_TYPE_UNKNOWN,
        HMODULE::default(),
        D3D11_CREATE_DEVICE_FLAG(0),
        None,
        D3D11_SDK_VERSION,
        Some(&mut device),
        None,
        Some(&mut gpu),
    )?;
    let (device, gpu) = (device.unwrap(), gpu.unwrap());
    let desc = D3D11_TEXTURE2D_DESC {
        Width: 4096,
        Height: 4096,
        ArraySize: 1,
        Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        ..Default::default()
    };
    let (mut texture, mut view, mut done) = (None, None, None);
    device.CreateTexture2D(&desc, None, Some(&mut texture))?;
    device.CreateShaderResourceView(texture.as_ref().unwrap(), None, Some(&mut view))?;
    let event = D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 };
    device.CreateQuery(&event, Some(&mut done))?;
    let (view, done, start) = (view.unwrap(), done.unwrap(), Instant::now());
    let mut rounds = 0u32;
    while start.elapsed().as_secs_f64() < seconds {
        (0..16).for_each(|_| gpu.GenerateMips(&view));
        gpu.End(&done);
        // Espera a placa terminar, para a fila não crescer sem limite.
        let mut ready = BOOL(0);
        while !ready.as_bool() {
            gpu.GetData(&done, Some((&raw mut ready).cast()), size_of::<BOOL>() as u32, 0)?;
            std::thread::yield_now();
        }
        rounds += 16;
    }
    println!("{{\"rounds\":{rounds}}}");
    Ok(())
}

fn main() -> Result<()> {
    let arg = |i: usize, or: f64| std::env::args().nth(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    if std::env::args().nth(1).as_deref() == Some("carga") {
        return unsafe { load(arg(2, 6.0)) };
    }
    let (fps, seconds) = (arg(1, 144.0), arg(2, 12.0));
    let class: PCWSTR = w!("alkaline-quadros");
    unsafe {
        let module = GetModuleHandleW(None)?;
        let c = WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: module.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&c);
        let title = w!("alkaline: teste do medidor de FPS");
        let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            title,
            style,
            60,
            60,
            480,
            270,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        let _ = SetForegroundWindow(h);

        let mut desc = DXGI_SWAP_CHAIN_DESC {
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 3,
            OutputWindow: h,
            Windowed: true.into(),
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        desc.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
        let (mut chain, mut device, mut gpu) = (None, None::<ID3D11Device>, None);
        D3D11CreateDeviceAndSwapChain(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
            None,
            D3D11_SDK_VERSION,
            Some(&desc),
            Some(&mut chain),
            Some(&mut device),
            None,
            Some(&mut gpu),
        )?;
        let (chain, device, gpu) = (chain.unwrap(), device.unwrap(), gpu.unwrap());

        let step = Duration::from_secs_f64(1.0 / fps);
        let (start, mut next, mut last) = (Instant::now(), Instant::now(), None::<Instant>);
        let mut frames: Vec<f32> = vec![];
        while start.elapsed().as_secs_f64() < seconds {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            let back: ID3D11Texture2D = chain.GetBuffer(0)?;
            let mut view = None;
            device.CreateRenderTargetView(&back, None, Some(&mut view))?;
            let light = (start.elapsed().as_secs_f32() * 2.0).sin() * 0.1 + 0.2;
            gpu.ClearRenderTargetView(view.as_ref().unwrap(), &[light, light, light, 1.0]);
            let slow = frames.len() % SLOW_EVERY == SLOW_EVERY - 1;
            next += step * if slow { 4 } else { 1 };
            wait_until(next);
            let now = Instant::now();
            chain.Present(0, DXGI_PRESENT(0)).ok()?;
            if let Some(l) = last.replace(now) {
                frames.push((now - l).as_secs_f32() * 1000.0);
            }
        }
        let s = smoothness(&frames);
        let total: f32 = frames.iter().sum();
        println!(
            "{{\"fps\":{:.2},\"low1\":{:.2},\"frames\":{}}}",
            frames.len() as f32 * 1000.0 / total,
            s.map_or(0.0, |s| s.low1),
            frames.len()
        );
    }
    Ok(())
}
