//! The check of the official plugins repository: its own script `scripts/validate.py`.

use std::process::Command;

use super::{Level, Report};
use crate::lang::tf;
use crate::project::Project;

/// Runs the script of the repository when the plugin is in the official plugins repository and
/// reports its lines for this plugin as errors.
pub fn validate(project: &Project, report: &mut Report) {
    if !project.official() {
        return;
    }
    let output = Command::new("python3")
        .arg("scripts/validate.py")
        .current_dir(&project.root)
        .output();
    let output = match output {
        Ok(output) => output,
        Err(error) => {
            report.add(
                Level::Note,
                "official.validate",
                tf!(
                    "python3 could not run scripts/validate.py: {error}",
                    "python3 无法运行 scripts/validate.py：{error}"
                ),
            );
            return;
        }
    };
    let name = project.folder.file_name().unwrap_or_default();
    let prefix = format!("- [{}] ", name.to_string_lossy());
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        if let Some(message) = line.trim().strip_prefix(&prefix) {
            report.add(Level::Error, "official.validate", message);
        }
    }
}
