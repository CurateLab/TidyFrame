//! GPU- und Datenträger-Last über die Windows-Leistungsindikatoren (PDH), herstellerunabhängig.
#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::Performance::*;

    pub struct Perf {
        query: isize,
        disk: isize,
        gpu: isize,
        has_disk: bool,
        has_gpu: bool,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    impl Perf {
        pub fn new() -> Option<Perf> {
            unsafe {
                let mut query: isize = 0;
                if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                    return None;
                }
                let mut disk: isize = 0;
                let mut gpu: isize = 0;
                let has_disk = PdhAddEnglishCounterW(query, wide("\\PhysicalDisk(_Total)\\% Disk Time").as_ptr(), 0, &mut disk) == 0;
                let has_gpu = PdhAddEnglishCounterW(query, wide("\\GPU Engine(*)\\Utilization Percentage").as_ptr(), 0, &mut gpu) == 0;
                PdhCollectQueryData(query);
                Some(Perf { query, disk, gpu, has_disk, has_gpu })
            }
        }

        /// (GPU %, Datenträger %); `None`, wenn nicht verfügbar.
        pub fn sample(&mut self) -> (Option<f32>, Option<f32>) {
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return (None, None);
                }
                let disk = if self.has_disk {
                    let mut v: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
                    if PdhGetFormattedCounterValue(self.disk, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut v) == 0 && v.CStatus == 0 {
                        Some((v.Anonymous.doubleValue as f32).clamp(0.0, 100.0))
                    } else {
                        None
                    }
                } else {
                    None
                };
                let gpu = if self.has_gpu { self.gpu_total() } else { None };
                (gpu, disk)
            }
        }

        unsafe fn gpu_total(&self) -> Option<f32> {
            let mut size: u32 = 0;
            let mut count: u32 = 0;
            // Erster Aufruf liefert die nötige Puffergröße (PDH_MORE_DATA).
            PdhGetFormattedCounterArrayW(self.gpu, PDH_FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut());
            if size == 0 {
                return None;
            }
            let mut buf = vec![0u8; size as usize + 64];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(self.gpu, PDH_FMT_DOUBLE, &mut size, &mut count, items) != 0 {
                return None;
            }
            // Je Engine-Typ summieren, der größte Wert zählt (wie im Task-Manager).
            let mut per_type: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
            for i in 0..count as usize {
                let it = &*items.add(i);
                let mut len = 0;
                while *it.szName.add(len) != 0 {
                    len += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(it.szName, len));
                let ty = name.rsplit("engtype_").next().unwrap_or("").to_string();
                *per_type.entry(ty).or_default() += it.FmtValue.Anonymous.doubleValue;
            }
            per_type.values().cloned().fold(None, |m: Option<f64>, v| Some(m.map_or(v, |x| x.max(v)))).map(|v| (v as f32).clamp(0.0, 100.0))
        }
    }

    impl Drop for Perf {
        fn drop(&mut self) {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct Perf;
    impl Perf {
        pub fn new() -> Option<Perf> {
            None
        }
        pub fn sample(&mut self) -> (Option<f32>, Option<f32>) {
            (None, None)
        }
    }
}

pub use imp::Perf;
