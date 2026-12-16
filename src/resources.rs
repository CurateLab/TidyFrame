//! Systemauslastung in Prozent und das Ressourcen-Budget (Regler).
use crate::perf::Perf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use sysinfo::{Pid, ProcessesToUpdate, System};

/// Anteil des PCs, den TidyFrame verwenden darf. Live änderbar.
#[derive(Clone)]
pub struct Budget {
    percent: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    cores: usize,
    /// Anteil am Arbeitsspeicher, den Bilddaten gleichzeitig belegen dürfen.
    ram_percent: Arc<AtomicUsize>,
    ram_total: u64,
    ram_in_flight: Arc<AtomicU64>,
    /// Anteil der GPU (wirkt bei der KI-Analyse ab v0.2).
    gpu_percent: Arc<AtomicUsize>,
}

pub struct MemPermit(Arc<AtomicU64>, u64);
impl Drop for MemPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(self.1, Ordering::SeqCst);
    }
}

pub struct Permit(Arc<AtomicUsize>);
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Budget {
    pub fn new(percent: usize) -> Self {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let mut sys = System::new();
        sys.refresh_memory();
        Budget {
            percent: Arc::new(AtomicUsize::new(percent.clamp(1, 100))),
            active: Arc::new(AtomicUsize::new(0)),
            cores,
            ram_percent: Arc::new(AtomicUsize::new(25)),
            ram_total: sys.total_memory().max(1),
            ram_in_flight: Arc::new(AtomicU64::new(0)),
            gpu_percent: Arc::new(AtomicUsize::new(75)),
        }
    }
    pub fn set_ram_percent(&self, p: usize) {
        self.ram_percent.store(p.clamp(1, 90), Ordering::SeqCst);
    }
    pub fn ram_percent(&self) -> usize {
        self.ram_percent.load(Ordering::SeqCst)
    }
    pub fn ram_cap_bytes(&self) -> u64 {
        self.ram_total / 100 * self.ram_percent() as u64
    }
    pub fn set_gpu_percent(&self, p: usize) {
        self.gpu_percent.store(p.clamp(1, 100), Ordering::SeqCst);
    }
    pub fn gpu_percent(&self) -> usize {
        self.gpu_percent.load(Ordering::SeqCst)
    }
    /// Reserviert Arbeitsspeicher für eine Datei; blockiert, bis das RAM-Limit es zulässt.
    /// Eine einzelne Datei darf immer laufen, auch wenn sie allein über dem Limit liegt.
    pub fn acquire_mem(&self, bytes: u64) -> MemPermit {
        loop {
            let cur = self.ram_in_flight.load(Ordering::SeqCst);
            if (cur == 0 || cur + bytes <= self.ram_cap_bytes())
                && self
                    .ram_in_flight
                    .compare_exchange(cur, cur + bytes, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            {
                return MemPermit(self.ram_in_flight.clone(), bytes);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    pub fn ram_in_flight(&self) -> u64 {
        self.ram_in_flight.load(Ordering::SeqCst)
    }
    pub fn set_percent(&self, p: usize) {
        self.percent.store(p.clamp(1, 100), Ordering::SeqCst);
    }
    pub fn percent(&self) -> usize {
        self.percent.load(Ordering::SeqCst)
    }
    pub fn cores(&self) -> usize {
        self.cores
    }
    /// Erlaubte gleichzeitige Arbeiter (mindestens 1).
    pub fn threads(&self) -> usize {
        ((self.cores * self.percent()) as f64 / 100.0).round().max(1.0) as usize
    }
    /// Blockiert, bis ein Arbeitsplatz im Budget frei ist. Das Limit gilt live.
    pub fn acquire(&self) -> Permit {
        loop {
            let cur = self.active.load(Ordering::SeqCst);
            if cur < self.threads()
                && self
                    .active
                    .compare_exchange(cur, cur + 1, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            {
                return Permit(self.active.clone());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub cpu_total: f32,
    pub cpu_self: f32,
    pub ram_total: f32,
    pub ram_self: f32,
    pub gpu: Option<f32>,
    pub disk: Option<f32>,
}

pub struct Monitor {
    sys: System,
    pid: Option<Pid>,
    nvml: Option<nvml_wrapper::Nvml>,
    perf: Option<Perf>,
}

impl Default for Monitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Monitor {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        Monitor {
            sys,
            pid: sysinfo::get_current_pid().ok(),
            nvml: nvml_wrapper::Nvml::init().ok(),
            perf: Perf::new(),
        }
    }

    /// Mindestens ~200 ms Abstand zwischen zwei Aufrufen halten.
    pub fn sample(&mut self) -> Stats {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        let cores = self.sys.cpus().len().max(1) as f32;
        let total_mem = self.sys.total_memory().max(1) as f32;
        let (mut cpu_self, mut ram_self) = (0.0, 0.0);
        if let Some(pid) = self.pid {
            self.sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
            if let Some(p) = self.sys.process(pid) {
                cpu_self = (p.cpu_usage() / cores).min(100.0);
                ram_self = p.memory() as f32 / total_mem * 100.0;
            }
        }
        let (perf_gpu, disk) = self.perf.as_mut().map(|p| p.sample()).unwrap_or((None, None));
        let nvml_gpu = self
            .nvml
            .as_ref()
            .and_then(|n| n.device_by_index(0).ok())
            .and_then(|d| d.utilization_rates().ok())
            .map(|u| u.gpu as f32);
        let gpu = nvml_gpu.or(perf_gpu);
        Stats {
            cpu_total: self.sys.global_cpu_usage(),
            cpu_self,
            ram_total: self.sys.used_memory() as f32 / total_mem * 100.0,
            ram_self,
            gpu,
            disk,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn threads_follow_percent() {
        let b = Budget::new(100);
        assert_eq!(b.threads(), b.cores());
        b.set_percent(1);
        assert_eq!(b.threads(), 1);
        b.set_ram_percent(10);
        let _a = b.acquire_mem(1);
        assert!(b.ram_in_flight() >= 1);
    }
}
