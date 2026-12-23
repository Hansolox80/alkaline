//! Programa de teste com ritmo de quadros conhecido, para conferir o medidor de FPS no PC real.
//!   cargo run --release --example quadros -- [FPS] [segundos]
//! Um quadro a cada 50 demora quatro vezes mais, para o 1% low também ter um valor conhecido.
//! No fim, escreve em JSON o que entregou, calculado como o medidor calcula.

use alkaline_lib::core::frametimes::smoothness;
use std::time::{Duration, Instant};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDeviceAndSwapChain, ID3D11Device, ID3D11Texture2D, D3D11_CREATE_DEVICE_FLAG, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC, DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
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

fn main() -> Result<()> {
    let arg = |i: usize, or: f64| std::env::args().nth(i).and_then(|a| a.parse().ok()).unwrap_or(or);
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
