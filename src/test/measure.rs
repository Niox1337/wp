//! Resident memory and CPU time of a process. Both are `None` on Windows and when the
//! platform tools are unavailable.

use std::fs;
use std::process::Command;

/// The resident memory of `pid` in megabytes. On Linux it is the peak so far.
pub fn memory_mb(pid: u32) -> Option<f64> {
    let kilobytes = if cfg!(windows) {
        return None;
    } else if cfg!(target_os = "linux") {
        let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        status
            .lines()
            .find_map(|line| line.strip_prefix("VmHWM:"))?
            .split_whitespace()
            .next()?
            .parse::<f64>()
            .ok()?
    } else {
        ps(pid, "rss")?.parse::<f64>().ok()?
    };
    Some(kilobytes / 1024.0)
}

/// The CPU time `pid` has used so far in milliseconds.
pub fn cpu_ms(pid: u32) -> Option<u64> {
    if cfg!(windows) {
        None
    } else if cfg!(target_os = "linux") {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        let ticks = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
        Some(ticks * 10)
    } else {
        let time = ps(pid, "time")?;
        let seconds = time.split(':').try_fold(0.0, |total, part| {
            Some(total * 60.0 + part.parse::<f64>().ok()?)
        })?;
        Some((seconds * 1000.0).round() as u64)
    }
}

/// One column of `ps` for `pid`.
fn ps(pid: u32, column: &str) -> Option<String> {
    let output = Command::new("ps")
        .args(["-o", &format!("{column}="), "-p", &pid.to_string()])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
