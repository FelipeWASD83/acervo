//! CPU and GPU use for the small corner readout. Sampled once a second, only while the window is visible and the
//! setting is on. CPU from GetSystemTimes; GPU from the Windows "GPU Engine" counters (3D engines, the busiest
//! graphics card), the same numbers the Task Manager shows.

use crate::state::AppState;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub static VISIBLE: AtomicBool = AtomicBool::new(true);

#[derive(serde::Serialize, Clone)]
struct Usage {
    cpu: Option<u32>,
    gpu: Option<u32>,
}

pub fn start(app: AppHandle, st: Arc<AppState>) {
    std::thread::spawn(move || {
        let mut cpu = imp::Cpu::new();
        let mut gpu = imp::Gpu::new();
        loop {
            std::thread::sleep(Duration::from_millis(1000));
            let on = VISIBLE.load(Ordering::Relaxed) && st.settings.lock().unwrap().show_usage;
            if !on {
                continue;
            }
            let u = Usage { cpu: cpu.sample(), gpu: gpu.as_mut().and_then(|g| g.sample()) };
            let _ = app.emit("usage", u);
        }
    });
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use windows::core::w;
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Performance::*;
    use windows::Win32::System::Threading::GetSystemTimes;

    fn ft(f: FILETIME) -> u64 {
        (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
    }

    pub struct Cpu {
        last: Option<(u64, u64)>,
    }

    impl Cpu {
        pub fn new() -> Cpu {
            Cpu { last: None }
        }
        fn read() -> Option<(u64, u64)> {
            let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
            unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
            // kernel time includes idle time
            Some((ft(idle), ft(kernel) + ft(user)))
        }
        pub fn sample(&mut self) -> Option<u32> {
            let now = Self::read()?;
            let prev = self.last.replace(now)?;
            let total = now.1.saturating_sub(prev.1);
            let idle = now.0.saturating_sub(prev.0);
            (total > 0).then(|| (100 * total.saturating_sub(idle) / total).min(100) as u32)
        }
    }

    pub struct Gpu {
        query: PDH_HQUERY,
        counter: PDH_HCOUNTER,
    }

    // the handles are only used from the sampling thread
    unsafe impl Send for Gpu {}

    impl Gpu {
        pub fn new() -> Option<Gpu> {
            let mut query = PDH_HQUERY::default();
            let mut counter = PDH_HCOUNTER::default();
            unsafe {
                if PdhOpenQueryW(None, 0, &mut query) != 0 {
                    return None;
                }
                if PdhAddEnglishCounterW(query, w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage"), 0, &mut counter) != 0 {
                    let _ = PdhCloseQuery(query);
                    return None;
                }
                let _ = PdhCollectQueryData(query);
            }
            Some(Gpu { query, counter })
        }

        pub fn sample(&mut self) -> Option<u32> {
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return None;
                }
                let (mut size, mut count) = (0u32, 0u32);
                let r = PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
                if r != PDH_MORE_DATA || size == 0 {
                    return Some(0);
                }
                // u64 backing keeps the item array aligned
                let mut buf = vec![0u64; (size as usize).div_ceil(8)];
                let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
                if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
                    return None;
                }
                // instance names look like "pid_123_luid_0x0_0x1234_phys_0_eng_0_engtype_3D": add per card, show the busiest
                let mut per_card: HashMap<String, f64> = HashMap::new();
                for i in 0..count as usize {
                    let it = &*items.add(i);
                    let name = it.szName.to_string().unwrap_or_default();
                    let card = name.split("_phys").next().and_then(|s| s.split("luid_").nth(1)).unwrap_or("").to_string();
                    *per_card.entry(card).or_default() += it.FmtValue.Anonymous.doubleValue;
                }
                Some(per_card.values().cloned().fold(0.0, f64::max).round().clamp(0.0, 100.0) as u32)
            }
        }
    }

    impl Drop for Gpu {
        fn drop(&mut self) {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct Cpu;
    impl Cpu {
        pub fn new() -> Cpu {
            Cpu
        }
        pub fn sample(&mut self) -> Option<u32> {
            None
        }
    }
    pub struct Gpu;
    impl Gpu {
        pub fn new() -> Option<Gpu> {
            None
        }
        pub fn sample(&mut self) -> Option<u32> {
            None
        }
    }
}
