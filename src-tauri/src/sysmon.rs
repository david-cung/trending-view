use serde::Serialize;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Debug, Clone, Serialize)]
pub struct ProcessUsage {
    pub pid: u32,
    pub name: String,
    pub memory_bytes: u64,
    pub cpu_percent: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResourceUsage {
    /// Core (Rust) process.
    pub core: ProcessUsage,
    /// Child processes (WebView helpers on Windows/Linux).
    pub children: Vec<ProcessUsage>,
    pub total_memory_bytes: u64,
    pub total_cpu_percent: f32,
    pub system_memory_bytes: u64,
    pub cpu_count: usize,
    /// Explains what is and is not included on this platform.
    pub coverage_note: &'static str,
}

pub struct Monitor {
    sys: Option<System>,
    pid: Pid,
}

impl Monitor {
    pub fn new() -> Self {
        let pid = sysinfo::get_current_pid().unwrap_or(Pid::from_u32(std::process::id()));
        Monitor {
            sys: System::new()
                .map_err(|e| tracing::warn!(error = %e, "process metrics unavailable"))
                .ok(),
            pid,
        }
    }

    /// CPU percentages are measured between consecutive calls, so the first
    /// sample after startup reports 0%.
    pub fn sample(&mut self) -> Option<ResourceUsage> {
        let sys = self.sys.as_mut()?;
        let kind = ProcessRefreshKind::nothing().with_memory().with_cpu();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        sys.refresh_memory();
        let sys = &*sys;
        let describe = |pid: Pid, p: &sysinfo::Process| ProcessUsage {
            pid: pid.as_u32(),
            name: p.name().to_string_lossy().into_owned(),
            memory_bytes: p.memory(),
            cpu_percent: p.cpu_usage(),
        };
        let core = sys
            .process(self.pid)
            .map(|p| describe(self.pid, p))
            .unwrap_or(ProcessUsage {
                pid: self.pid.as_u32(),
                name: "core".into(),
                memory_bytes: 0,
                cpu_percent: 0.0,
            });
        // Direct children and grandchildren (WebView2 / WebKitGTK helpers).
        let mut children = Vec::new();
        let mut parents = vec![self.pid];
        for _ in 0..2 {
            let mut next = Vec::new();
            for (pid, p) in sys.processes() {
                if p.parent().is_some_and(|pp| parents.contains(&pp))
                    && !children
                        .iter()
                        .any(|c: &ProcessUsage| c.pid == pid.as_u32())
                {
                    children.push(describe(*pid, p));
                    next.push(*pid);
                }
            }
            parents = next;
        }
        let total_memory_bytes =
            core.memory_bytes + children.iter().map(|c| c.memory_bytes).sum::<u64>();
        let total_cpu_percent =
            core.cpu_percent + children.iter().map(|c| c.cpu_percent).sum::<f32>();
        Some(ResourceUsage {
            total_memory_bytes,
            total_cpu_percent,
            system_memory_bytes: sys.total_memory(),
            cpu_count: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1),
            coverage_note: if cfg!(target_os = "macos") {
                "macOS runs WKWebView content in system-managed WebKit XPC processes that are not children of the app; their memory is not included here. Use Activity Monitor to see the total."
            } else {
                "Includes the core process and its WebView child processes."
            },
            core,
            children,
        })
    }
}
