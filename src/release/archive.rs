//! The archives of the prebuilt programs: one ZIP archive per platform and architecture.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// The keys of `main.binaries`, which are a platform and an architecture.
pub const KEYS: [&str; 6] = [
    "macos-arm64",
    "macos-x64",
    "linux-arm64",
    "linux-x64",
    "windows-arm64",
    "windows-x64",
];

/// The platform of a key.
pub fn platform(key: &str) -> &str {
    key.split_once('-').map_or(key, |(platform, _)| platform)
}

/// The key of the machine wp runs on.
pub fn current_key() -> Option<&'static str> {
    let platform = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        return None;
    };
    let architecture = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86_64") {
        "x64"
    } else {
        return None;
    };
    let key = format!("{platform}-{architecture}");
    KEYS.into_iter().find(|known| *known == key)
}

/// The SHA-256 of `bytes` as lowercase hexadecimal digits.
pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Writes a ZIP archive at `archive` that holds `program` at its root under `name`. Programs
/// of macOS and Linux keep the executable bit. Returns the SHA-256 and the size of the archive.
pub fn write(
    program: &Path,
    name: &str,
    key: &str,
    archive: &Path,
) -> Result<(String, u64), String> {
    let failed =
        |path: &Path, error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
    let bytes = fs::read(program).map_err(|error| failed(program, &error))?;
    let file = File::create(archive).map_err(|error| failed(archive, &error))?;
    let mut zip = ZipWriter::new(file);
    let mode = if platform(key) == "windows" {
        0o644
    } else {
        0o755
    };
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(mode);
    zip.start_file(name, options)
        .map_err(|error| failed(archive, &error))?;
    zip.write_all(&bytes)
        .map_err(|error| failed(archive, &error))?;
    zip.finish().map_err(|error| failed(archive, &error))?;
    let packed = fs::read(archive).map_err(|error| failed(archive, &error))?;
    Ok((sha256(&packed), packed.len() as u64))
}
