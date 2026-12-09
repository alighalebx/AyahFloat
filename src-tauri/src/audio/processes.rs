use std::collections::{HashMap, HashSet};

use serde::Serialize;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioProcessInfo {
    pub name: String,
    pub display_name: String,
    pub root_pid: u32,
    pub process_count: usize,
    pub is_browser: bool,
}

const KNOWN_BROWSERS: &[(&str, &str)] = &[
    ("chrome.exe", "Google Chrome"),
    ("msedge.exe", "Microsoft Edge"),
    ("firefox.exe", "Mozilla Firefox"),
    ("brave.exe", "Brave Browser"),
    ("opera.exe", "Opera"),
    ("vivaldi.exe", "Vivaldi"),
    ("zen.exe", "Zen Browser"),
    ("arc.exe", "Arc Browser"),
    ("waterfox.exe", "Waterfox"),
];

const IGNORED_SYSTEM_PROCESSES: &[&str] = &[
    "system",
    "idle",
    "registry",
    "memory compression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "svchost.exe",
    "fontdrvhost.exe",
    "dwm.exe",
    "conhost.exe",
    "dllhost.exe",
    "sihost.exe",
    "taskhostw.exe",
    "ctfmon.exe",
    "runtimebroker.exe",
    "searchhost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "textinputhost.exe",
    "wudfhost.exe",
    "spoolsv.exe",
    "audiodg.exe",
    "winlogon.exe",
];

struct ProcMeta {
    pid: u32,
    parent_pid: Option<u32>,
    start_time: u64,
}

fn browser_display_name(exe_lower: &str) -> Option<&'static str> {
    KNOWN_BROWSERS
        .iter()
        .find(|(name, _)| *name == exe_lower)
        .map(|(_, display)| *display)
}

fn pick_root_pid(procs: &[ProcMeta]) -> u32 {
    let pids_in_group: HashSet<u32> = procs.iter().map(|p| p.pid).collect();
    let roots: Vec<&ProcMeta> = procs
        .iter()
        .filter(|p| {
            p.parent_pid
                .map(|ppid| !pids_in_group.contains(&ppid))
                .unwrap_or(true)
        })
        .collect();

    let pool: Vec<&ProcMeta> = if roots.is_empty() {
        procs.iter().collect()
    } else {
        roots
    };

    pool.into_iter()
        .min_by_key(|p| (p.start_time, p.pid))
        .map(|p| p.pid)
        .unwrap_or(0)
}

/// Lists running desktop applications suitable for WASAPI process loopback,
/// resolving each multi-process app (such as Chrome/Edge/Firefox) to its root PID.
pub fn list_audio_processes() -> Vec<AudioProcessInfo> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing(),
    );

    let mut grouped: HashMap<String, Vec<ProcMeta>> = HashMap::new();
    let self_pid = std::process::id();

    for (pid, proc_info) in sys.processes() {
        let pid_u32 = pid.as_u32();
        if pid_u32 == 0 || pid_u32 == self_pid {
            continue;
        }
        let exe_lower = proc_info.name().to_string_lossy().to_lowercase();
        if exe_lower.is_empty() || IGNORED_SYSTEM_PROCESSES.contains(&exe_lower.as_str()) {
            continue;
        }
        grouped.entry(exe_lower).or_default().push(ProcMeta {
            pid: pid_u32,
            parent_pid: proc_info.parent().map(|p| p.as_u32()),
            start_time: proc_info.start_time(),
        });
    }

    let mut items: Vec<AudioProcessInfo> = grouped
        .into_iter()
        .map(|(exe_lower, procs)| {
            let root_pid = pick_root_pid(&procs);
            let known = browser_display_name(&exe_lower);
            let is_browser = known.is_some();
            let display_name = match known {
                Some(friendly) => format!("{friendly} ({exe_lower})"),
                None => exe_lower.clone(),
            };
            AudioProcessInfo {
                name: exe_lower,
                display_name,
                root_pid,
                process_count: procs.len(),
                is_browser,
            }
        })
        .collect();

    items.sort_by(|a, b| {
        b.is_browser
            .cmp(&a.is_browser)
            .then_with(|| a.display_name.cmp(&b.display_name))
    });

    items
}

/// Resolves the current root PID for a given process executable name (case-insensitive).
pub fn resolve_process_root_pid(exe_name: &str) -> Option<u32> {
    let target = exe_name.to_lowercase();
    list_audio_processes()
        .into_iter()
        .find(|p| p.name == target)
        .map(|p| p.root_pid)
}
