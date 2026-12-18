//! Samples the network connections and the files open for writing of a process and its children.
//! Uses `lsof` on macOS and `/proc` on Linux.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Report, Workspace};
use crate::lang::{t, tf};
use crate::project::Project;

fn network() -> &'static str {
    t!("makes no network connection", "不建立网络连接")
}

fn files() -> &'static str {
    t!(
        "writes no file outside the test project and the temporary folder",
        "不写入测试项目和临时目录之外的文件"
    )
}

/// Something a process holds open.
enum Open {
    Connection(String),
    Write(PathBuf),
}

pub struct Watch {
    /// The folders a process may write in.
    allowed: Vec<PathBuf>,
    /// Whether the plugin has the file permission with the scope `all`.
    anywhere: bool,
    /// Why nothing can be sampled.
    unavailable: Option<String>,
    connections: BTreeSet<String>,
    files: BTreeSet<String>,
}

impl Watch {
    /// A watch for the process that `command` starts. A Deno process may also write its cache.
    pub fn new(project: &Project, workspace: &Workspace, command: &[String]) -> Self {
        let temporary = std::env::temp_dir();
        let mut allowed = vec![
            workspace.root.clone(),
            dunce::canonicalize(&temporary).unwrap_or(temporary),
        ];
        let program = command.first().map(Path::new).and_then(Path::file_stem);
        if program.is_some_and(|program| program == "deno") {
            allowed.extend(deno_cache());
        }
        let permissions = project.manifest()["permissions"].as_array();
        let anywhere = permissions
            .into_iter()
            .flatten()
            .any(|permission| permission["kind"] == "file" && permission["scope"] == "all");
        Self {
            allowed,
            anywhere,
            unavailable: cfg!(windows).then(|| {
                t!(
                    "wp cannot sample them on Windows",
                    "wp 无法在 Windows 上对它们采样"
                )
                .to_owned()
            }),
            connections: BTreeSet::new(),
            files: BTreeSet::new(),
        }
    }

    /// Records what the process `pid` and its descendants hold open now.
    pub fn sample(&mut self, pid: u32) {
        if self.unavailable.is_some() {
            return;
        }
        let pids = family(pid);
        let found = if cfg!(target_os = "linux") {
            Ok(proc_open(&pids))
        } else {
            lsof_open(&pids)
        };
        match found {
            Ok(found) => {
                for item in found {
                    match item {
                        Open::Connection(remote) => {
                            self.connections.insert(remote);
                        }
                        Open::Write(path)
                            if !self.allowed.iter().any(|dir| path.starts_with(dir)) =>
                        {
                            self.files.insert(path.display().to_string());
                        }
                        Open::Write(_) => {}
                    }
                }
            }
            Err(reason) => self.unavailable = Some(reason),
        }
    }

    /// Adds the checks for what the samples found.
    pub fn finish(&self, report: &mut Report) {
        if let Some(reason) = &self.unavailable {
            report.skip(network(), reason);
            report.skip(files(), reason);
            return;
        }
        let list = |items: &BTreeSet<String>, line: fn(&str) -> String| {
            let lines: Vec<String> = items.iter().map(|item| line(item)).collect();
            (!lines.is_empty()).then(|| lines.join("\n"))
        };
        report.add(
            network(),
            list(&self.connections, |item| {
                tf!("connected to {item}", "连接到 {item}")
            }),
        );
        if self.anywhere {
            report.skip(
                files(),
                t!(
                    "the plugin has the file permission with the scope all",
                    "插件拥有 scope 为 all 的 file 权限"
                ),
            );
        } else {
            report.add(
                files(),
                list(&self.files, |item| {
                    tf!("opened for writing: {item}", "以写入方式打开：{item}")
                }),
            );
        }
    }
}

/// The folder where Deno keeps its cache.
fn deno_cache() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("DENO_DIR") {
        return Some(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        home.map(|home| home.join("Library/Caches/deno"))
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("deno"))
    } else {
        let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
        base.or_else(|| home.map(|home| home.join(".cache")))
            .map(|dir| dir.join("deno"))
    }
}

/// `pid` and the ids of all its descendants.
fn family(pid: u32) -> Vec<u32> {
    let Ok(output) = Command::new("ps").args(["-A", "-o", "pid=,ppid="]).output() else {
        return vec![pid];
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let pairs: Vec<(u32, u32)> = text
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(|number| number.parse().ok());
            Some((numbers.next()??, numbers.next()??))
        })
        .collect();
    let mut found = vec![pid];
    let mut next = 0;
    while let Some(&parent) = found.get(next) {
        found.extend(
            pairs
                .iter()
                .filter(|(_, ppid)| *ppid == parent)
                .map(|(id, _)| *id),
        );
        next += 1;
    }
    found
}

/// What `lsof` lists for `pids`. Fails when `lsof` cannot be started.
fn lsof_open(pids: &[u32]) -> Result<Vec<Open>, String> {
    let list: Vec<String> = pids.iter().map(u32::to_string).collect();
    let output = Command::new("lsof")
        .args(["-nP", "-w", "-F", "pfatn", "-p", &list.join(",")])
        .output()
        .map_err(|error| tf!("lsof cannot be run: {error}", "无法运行 lsof：{error}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut found = Vec::new();
    let (mut access, mut kind) = (String::new(), String::new());
    for line in text.lines() {
        let Some((field, value)) = line.split_at_checked(1) else {
            continue;
        };
        match field {
            "f" => (access, kind) = (String::new(), String::new()),
            "a" => access = value.to_owned(),
            "t" => kind = value.to_owned(),
            "n" => match (kind.as_str(), value.split_once("->")) {
                ("REG", _) if access == "w" || access == "u" => {
                    found.push(Open::Write(PathBuf::from(value)));
                }
                ("IPv4" | "IPv6", Some((_, remote))) if !loopback(remote) => {
                    found.push(Open::Connection(remote.to_owned()));
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok(found)
}

/// Whether the address `host:port` as `lsof` writes it is on this machine.
fn loopback(address: &str) -> bool {
    let host = address.rsplit_once(':').map_or(address, |(host, _)| host);
    host.trim_matches(['[', ']'])
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.to_canonical().is_loopback())
}

/// What the processes `pids` hold open, read from `/proc`.
fn proc_open(pids: &[u32]) -> Vec<Open> {
    let mut found = Vec::new();
    for pid in pids {
        let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
            continue;
        };
        let mut sockets = HashSet::new();
        for fd in fds.flatten() {
            let Ok(target) = fs::read_link(fd.path()) else {
                continue;
            };
            let name = target.to_string_lossy();
            if let Some(inode) = name
                .strip_prefix("socket:[")
                .and_then(|rest| rest.strip_suffix(']'))
            {
                sockets.insert(inode.to_owned());
                continue;
            }
            let info = format!("/proc/{pid}/fdinfo/{}", fd.file_name().to_string_lossy());
            let flags = fs::read_to_string(info).ok().and_then(|info| {
                let flags = info.lines().find_map(|line| line.strip_prefix("flags:"))?;
                u32::from_str_radix(flags.trim(), 8).ok()
            });
            if flags.is_some_and(|flags| flags & 3 != 0)
                && fs::metadata(&target).is_ok_and(|meta| meta.is_file())
            {
                found.push(Open::Write(target));
            }
        }
        for table in ["tcp", "tcp6", "udp", "udp6"] {
            let Ok(text) = fs::read_to_string(format!("/proc/{pid}/net/{table}")) else {
                continue;
            };
            for line in text.lines().skip(1) {
                let fields: Vec<&str> = line.split_whitespace().collect();
                let (Some(remote), Some(state), Some(inode)) =
                    (fields.get(2), fields.get(3), fields.get(9))
                else {
                    continue;
                };
                if *state == "0A" || !sockets.contains(*inode) {
                    continue;
                }
                if let Some((ip, port)) = address(remote)
                    && !ip.is_unspecified()
                    && !ip.to_canonical().is_loopback()
                {
                    found.push(Open::Connection(format!("{ip}:{port}")));
                }
            }
        }
    }
    found
}

/// The address and port of an entry of `/proc/net/tcp`, written as hexadecimal words of the
/// machine byte order.
fn address(text: &str) -> Option<(IpAddr, u16)> {
    let (ip, port) = text.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let bytes: Vec<u8> = (0..ip.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(ip.get(at..at + 2)?, 16).ok())
        .collect::<Option<_>>()?;
    let mut octets = [0; 16];
    for (word, chunk) in bytes.chunks(4).enumerate() {
        for (at, byte) in chunk.iter().rev().enumerate() {
            *octets.get_mut(word * 4 + at)? = *byte;
        }
    }
    let ip = match bytes.len() {
        4 => IpAddr::from([octets[0], octets[1], octets[2], octets[3]]),
        16 => IpAddr::from(octets),
        _ => return None,
    };
    Some((ip, port))
}
