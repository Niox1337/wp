//! `wp dev --as-user`: puts the plugin into the profile the way Winc installs an archive.

use std::fs::{self, File};
use std::io::{self, Cursor, ErrorKind};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use zip::ZipArchive;

use super::{Profile, entry, permissions, update_json};
use crate::build::Built;
use crate::lang::tf;
use crate::pack;
use crate::project::Project;

/// What `--as-user` put into the profile.
pub struct Installed {
    /// The archive of the plugin as it is in the folder now.
    pub archive: PathBuf,
    /// Whether the older version is installed and approved.
    pub updating: bool,
}

/// Packs the plugin and installs `from` or, without it, that archive into the profile as an
/// installed plugin. The plugin is approved only when it comes from `from`.
pub fn run(
    project: &Project,
    winc: &Path,
    profile: &Profile,
    built: &Built,
    from: Option<&Path>,
) -> Result<Installed, String> {
    let folder = project.root.join(".wp/pack");
    fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let name = format!("{}-{}.zip", project.id(), project.version());
    let archive = pack::make(project, winc, &folder.join(name))?.path;
    let source = from.unwrap_or(&archive);
    let bytes = fs::read(source).map_err(|error| format!("{}: {error}", source.display()))?;
    let (_, manifest) =
        pack::verify(&bytes, None).map_err(|error| format!("{}: {error}", source.display()))?;
    let text = |key: &str| {
        manifest
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    if text("id") != project.id() {
        return Err(tf!(
            "{} holds the plugin {}, not {}",
            "{} 中的插件是 {}，而不是 {}",
            source.display(),
            text("id"),
            project.id()
        ));
    }
    let plugins = profile.config.join("plugins");
    let stage = plugins.join(format!("~winc-plugin-wp-{}", std::process::id()));
    let failed = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    match fs::remove_dir_all(&stage) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(failed(&stage, error)),
        _ => {}
    }
    unpack(&bytes, &stage)?;
    if let Some(program) = built.program.as_ref().filter(|_| built.built) {
        let bin = stage.join(".winc-bin");
        fs::create_dir_all(&bin).map_err(|error| failed(&bin, error))?;
        let copy = bin.join(program.file_name().unwrap_or_default());
        fs::copy(program, &copy).map_err(|error| failed(&copy, error))?;
    }
    let dest = plugins.join(project.id());
    match fs::remove_dir_all(&dest) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(failed(&dest, error)),
        _ => {}
    }
    fs::rename(&stage, &dest).map_err(|error| failed(&dest, error))?;
    update_json(&profile.state_file(), |state| {
        if from.is_some() {
            let permissions = permissions(&manifest);
            entry(state, "approvedPlugins")?.insert(
                project.id().to_owned(),
                json!({
                    "version": text("version"),
                    "permissions": permissions,
                    "granted": permissions,
                }),
            );
        } else if let Some(approved) = state.get_mut("approvedPlugins") {
            approved
                .as_object_mut()
                .map(|approved| approved.remove(project.id()));
        }
        Ok(())
    })?;
    Ok(Installed {
        archive,
        updating: from.is_some(),
    })
}

/// Writes the files of the archive `bytes` into the new folder `into`. Files with an executable
/// bit in the archive get one.
fn unpack(bytes: &[u8], into: &Path) -> Result<(), String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|error| error.to_string())?;
    for index in 0..zip.len() {
        let mut item = zip.by_index(index).map_err(|error| error.to_string())?;
        let Some(path) = item.enclosed_name().filter(|_| !item.is_dir()) else {
            continue;
        };
        let path = into.join(path);
        let failed = |error: io::Error| format!("{}: {error}", path.display());
        fs::create_dir_all(path.parent().unwrap_or(into)).map_err(failed)?;
        let mut file = File::create(&path).map_err(failed)?;
        io::copy(&mut item, &mut file).map_err(failed)?;
        #[cfg(unix)]
        if item.unix_mode().is_some_and(|mode| mode & 0o111 != 0) {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).map_err(failed)?;
        }
    }
    Ok(())
}
