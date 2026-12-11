//! A stand-in "game" for the tests: does nothing for a while, then exits. The time comes from the first numeric
//! argument or FAKEGAME_SECS (so it can also pose as an emulator called with "-f -g <file>"), 5 seconds by default.
//!
//! `--present <fps>` makes it draw instead: a hidden window (never shown) with a Direct3D 11 swap chain on the
//! software renderer (WARP, so no graphics card is used), presented at about that rate, which gives the watcher's frame
//! rate counter real Present events. `--etl <file>` also records this process's own DXGI events to that file, through
//! a private in-process trace session (allowed without administrator), for `acervo-tray --fps-file`.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // the values of --present and --etl are not the time
    let taken: Vec<usize> = args.iter().enumerate().filter(|(_, a)| *a == "--present" || *a == "--etl").map(|(i, _)| i + 1).collect();
    let secs: u64 = args
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(i, _)| !taken.contains(i))
        .find_map(|(_, a)| a.parse().ok())
        .or_else(|| std::env::var("FAKEGAME_SECS").ok()?.parse().ok())
        .unwrap_or(5);
    let opt = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    #[cfg(windows)]
    if let Some(rate) = opt("--present").and_then(|r| r.parse::<f64>().ok()) {
        present::run(rate, secs, opt("--etl"));
        return;
    }
    let _ = opt;
    std::thread::sleep(std::time::Duration::from_secs(secs));
}

#[cfg(windows)]
mod present {
    use std::time::{Duration, Instant};
    use windows::core::{w, GUID, PCWSTR};
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::System::Diagnostics::Etw::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;

    const DXGI: GUID = GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);

    unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, wp, lp) }
    }

    pub fn run(rate: f64, secs: u64, etl: Option<String>) {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap();
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: w!("FakeGamePresent"), ..Default::default() };
            RegisterClassW(&wc);
            // never shown
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("FakeGamePresent"), w!("fakegame"), WS_OVERLAPPED, 0, 0, 64, 64, None, None, Some(hinst.into()), None).unwrap();
            let mut dev = None;
            let mut ctx = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)).unwrap();
            let (dev, ctx) = (dev.unwrap(), ctx.unwrap());
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 64,
                Height: 64,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForHwnd(&dev, hwnd, &desc, None, None).unwrap();
            let back: ID3D11Texture2D = chain.GetBuffer(0).unwrap();
            let mut rtv = None;
            dev.CreateRenderTargetView(&back, None, Some(&mut rtv)).unwrap();
            let rtv = rtv.unwrap();

            let session = etl.as_deref().map(start_private);

            let frame = Duration::from_secs_f64(1.0 / rate);
            let end = Instant::now() + Duration::from_secs(secs);
            let mut next = Instant::now();
            let mut n = 0u32;
            while Instant::now() < end {
                let c = (n % 255) as f32 / 255.0;
                ctx.ClearRenderTargetView(&rtv, &[c, 0.2, 0.4, 1.0]);
                let _ = chain.Present(0, DXGI_PRESENT(0));
                n += 1;
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                next += frame;
                let now = Instant::now();
                if next > now {
                    spin_sleep(next - now);
                } else {
                    next = now;
                }
            }
            if let Some(s) = session {
                stop_private(s);
            }
            println!("{n} frames in {secs} s");
        }
    }

    /// Sleeps most of the time and spins the last stretch, so the frame times stay even.
    fn spin_sleep(d: Duration) {
        let until = Instant::now() + d;
        if d > Duration::from_millis(2) {
            std::thread::sleep(d - Duration::from_millis(2));
        }
        while Instant::now() < until {
            std::hint::spin_loop();
        }
    }

    struct Private {
        handle: CONTROLTRACE_HANDLE,
        props: Vec<u64>,
    }

    fn props(file: &str) -> Vec<u64> {
        let base = std::mem::size_of::<EVENT_TRACE_PROPERTIES>();
        let name: Vec<u16> = "FakeGameFps\0".encode_utf16().collect();
        let path: Vec<u16> = file.encode_utf16().chain(Some(0)).collect();
        let size = base + (name.len() + path.len()) * 2 + 16;
        let mut buf = vec![0u64; size.div_ceil(8)];
        let p = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
        unsafe {
            (*p).Wnode.BufferSize = (buf.len() * 8) as u32;
            (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
            (*p).Wnode.ClientContext = 1;
            (*p).Wnode.Guid = DXGI;
            (*p).LogFileMode = EVENT_TRACE_PRIVATE_LOGGER_MODE | EVENT_TRACE_PRIVATE_IN_PROC | EVENT_TRACE_FILE_MODE_SEQUENTIAL;
            (*p).LoggerNameOffset = base as u32;
            (*p).LogFileNameOffset = (base + name.len() * 2) as u32;
            let bytes = buf.as_mut_ptr() as *mut u8;
            std::ptr::copy_nonoverlapping(path.as_ptr() as *const u8, bytes.add(base + name.len() * 2), path.len() * 2);
        }
        buf
    }

    fn start_private(file: &str) -> Private {
        let mut buf = props(file);
        let mut handle = CONTROLTRACE_HANDLE::default();
        let name: Vec<u16> = "FakeGameFps\0".encode_utf16().collect();
        let e = unsafe { StartTraceW(&mut handle, PCWSTR(name.as_ptr()), buf.as_mut_ptr() as *mut _) };
        assert_eq!(e, ERROR_SUCCESS, "private trace session refused ({})", e.0);
        let e = unsafe { EnableTraceEx2(handle, &DXGI, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, 5, 0x2, 0, 0, None) };
        assert_eq!(e, ERROR_SUCCESS, "DXGI provider not enabled ({})", e.0);
        Private { handle, props: buf }
    }

    fn stop_private(mut s: Private) {
        let name: Vec<u16> = "FakeGameFps\0".encode_utf16().collect();
        let e = unsafe { ControlTraceW(s.handle, PCWSTR(name.as_ptr()), s.props.as_mut_ptr() as *mut _, EVENT_TRACE_CONTROL_STOP) };
        assert_eq!(e, ERROR_SUCCESS, "private trace session not stopped ({})", e.0);
    }
}
