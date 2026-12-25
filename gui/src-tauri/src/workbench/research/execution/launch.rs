//! Resolve and fingerprint the same executable and environment used at launch.
use super::adapters;
use super::file_identity::{hash_regular_file, hash_resolved_file};
use super::types::ExecutionProfile;
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn profile_environment<'a>(profile: &'a ExecutionProfile, key: &str) -> Option<&'a str> {
    profile
        .environment
        .as_object()?
        .iter()
        .find(|(k, _)| {
            if cfg!(windows) {
                k.eq_ignore_ascii_case(key)
            } else {
                *k == key
            }
        })
        .and_then(|(_, value)| value.as_str())
}

/// The PATH a host command runs with.
pub(super) fn effective_path(profile: &ExecutionProfile) -> String {
    let path = profile_environment(profile, "PATH")
        .map(str::to_owned)
        .unwrap_or_else(crate::env::full_path);
    // latexmk launches sibling engines and bibliography tools. A detected or
    // manually chosen distribution must work even when absent from the GUI PATH.
    if profile.adapter == "latex" && Path::new(&profile.argv[0]).is_absolute() {
        if let Some(bin) = Path::new(&profile.argv[0]).parent() {
            let paths = std::iter::once(bin.to_path_buf()).chain(std::env::split_paths(&path));
            if let Ok(joined) = std::env::join_paths(paths) {
                return joined.to_string_lossy().into_owned();
            }
        }
    }
    path
}

/// Stands for Pipeline's own bundled Poppler folder in a fingerprinted PATH.
/// Neither token may hold a PATH separator, or joining the entries fails.
const BUNDLED_POPPLER: &str = "<pipeline-poppler>";
/// Stands for the mount folder of a running AppImage.
const APP_IMAGE: &str = "<pipeline-appdir>";

/// The PATH as authorized. Pipeline puts its bundled Poppler folder first,
/// and an AppImage mounts at a new folder on every start, so those entries
/// become fixed tokens. Otherwise every restart, or a moved app, would
/// change the fingerprint of an unchanged command.
pub(super) fn path_identity(path: &str) -> String {
    let appdir = std::env::var_os("APPIMAGE")
        .and(std::env::var_os("APPDIR"))
        .map(PathBuf::from)
        .and_then(|dir| fs::canonicalize(dir).ok());
    normalized_path(path, crate::env::bundled_poppler_dir(), appdir.as_deref())
}

fn normalized_path(path: &str, bundled: Option<&Path>, appdir: Option<&Path>) -> String {
    if bundled.is_none() && appdir.is_none() {
        return path.to_string();
    }
    let entries = std::env::split_paths(path).map(|entry| {
        if bundled.is_some_and(|bundled| entry == bundled) {
            return PathBuf::from(BUNDLED_POPPLER);
        }
        match appdir.and_then(|root| entry.strip_prefix(root).ok()) {
            Some(inside) => Path::new(APP_IMAGE).join(inside),
            None => entry,
        }
    });
    std::env::join_paths(entries)
        .map(|joined| joined.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string())
}

pub(crate) fn launch_manifest(profile: &ExecutionProfile) -> WorkbenchResult<Value> {
    let requested = Path::new(&profile.argv[0]);
    let path = effective_path(profile);
    let pathext = profile_environment(profile, "PATHEXT")
        .map(std::ffi::OsString::from)
        .or_else(|| std::env::var_os("PATHEXT"));
    let resolved = crate::deps::resolve_command_at(&profile.argv[0], std::ffi::OsStr::new(&path),
        Path::new(&profile.cwd), cfg!(windows), pathext.as_deref())
        .ok_or_else(|| WorkbenchError::invalid("Execution program is missing or not executable. Install it or configure its absolute path; arbitrary batch wrappers are unsupported."))?;
    let prefix: Vec<String> = resolved
        .prefix_args()
        .iter()
        .map(|arg| {
            arg.to_str()
                .map(str::to_owned)
                .ok_or_else(|| WorkbenchError::invalid("Execution arguments must be UTF-8"))
        })
        .collect::<WorkbenchResult<_>>()?;
    // Preserve the invocation path: Python discovers a venv beside that path,
    // and multicall binaries may also distinguish their aliases. Hash the target.
    let invocation_path = resolved.program().to_owned();
    let executable = fs::canonicalize(&invocation_path)
        .map_err(|e| WorkbenchError::storage("Failed to resolve execution program", e))?;
    let python_environment = if requested.file_name().is_some_and(|s| {
        s.to_string_lossy()
            .to_ascii_lowercase()
            .starts_with("python")
    }) {
        let config = invocation_path
            .parent()
            .and_then(Path::parent)
            .map(|p| p.join("pyvenv.cfg"));
        if let Some(config) = config.filter(|p| p.is_file()) {
            let (_, hash, size) = hash_resolved_file(&config, "Python environment")?;
            json!({"configuration":config,"hash":hash,"size":size})
        } else {
            Value::Null
        }
    } else {
        Value::Null
    };
    let (hash, size) = hash_regular_file(&executable).map_err(|problem| {
        WorkbenchError::invalid(format!("The execution program {}", problem.reason()))
    })?;
    let mut launch_files = Vec::new();
    let document_extensions = adapters::launch_file_extensions(&profile.adapter);
    for argument in prefix.iter().chain(profile.argv.iter().skip(1)) {
        let path = Path::new(argument);
        if !path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| {
                let ext = ext.to_ascii_lowercase();
                [
                    "sh", "bash", "zsh", "py", "r", "jl", "do", "pl", "rb", "tex", "js", "cjs",
                    "mjs",
                ]
                .contains(&ext.as_str())
                    || document_extensions.contains(&ext.as_str())
            })
        {
            continue;
        }
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            Path::new(&profile.cwd).join(path)
        };
        if path.is_file() {
            let (path, hash, size) = hash_resolved_file(&path, "launch script")?;
            launch_files.push(json!({"path":path,"hash":hash,"size":size}));
        }
    }
    let mut startup = Vec::new();
    const ZSH_STARTUP: [&str; 4] = [".zshenv", ".zprofile", ".zshrc", ".zlogin"];
    const BASH_STARTUP: [&str; 4] = [".bash_profile", ".bash_login", ".profile", ".bashrc"];
    // `/bin/zsh` keeps its original identity for every adapter. Other launcher
    // shells are recognized only for Stata custom launchers.
    let startup_files = if profile.argv[0] == "/bin/zsh"
        || (adapters::waits_for_stata_launcher(&profile.adapter, &profile.argv)
            && profile.argv[0].ends_with("/zsh"))
    {
        Some((ZSH_STARTUP, true))
    } else if adapters::waits_for_stata_launcher(&profile.adapter, &profile.argv) {
        Some((BASH_STARTUP, false))
    } else {
        None
    };
    if let Some((names, honors_zdotdir)) = startup_files {
        let zdotdir = honors_zdotdir
            .then(|| {
                profile
                    .environment
                    .get("ZDOTDIR")
                    .and_then(Value::as_str)
                    .map(PathBuf::from)
                    .or_else(|| std::env::var_os("ZDOTDIR").map(PathBuf::from))
            })
            .flatten();
        if let Some(home) = zdotdir.or_else(crate::home::dir) {
            for name in names {
                let path = home.join(name);
                startup.push(if path.is_file() {
                    let (_, hash, size) = hash_resolved_file(&path, "shell startup file")?;
                    json!({"path":path,"hash":hash,"size":size})
                } else {
                    json!({"path":path,"missing":true})
                });
            }
        }
    }
    let mut manifest = json!({"executable":executable,"invocationPath":invocation_path,"prefixArgs":prefix,"path":path_identity(&path),"pathExt":pathext.map(|s| s.to_string_lossy().into_owned()),"pythonEnvironment":python_environment,"hash":hash,"size":size,"shellStartupFiles":startup,"launchFiles":launch_files,"coverage":"executable, directly referenced launch scripts, known shell startup files and declared inputs; shell-string and transitive dependencies require explicit input declarations"});
    // Structured adapters add their environment files. Profiles without one
    // keep the exact launch identity they were authorized with.
    if let Some(names) = adapters::environment_files(&profile.adapter, &profile.argv) {
        if let Some(script) =
            adapters::launch_script(&profile.adapter, &profile.argv, cfg!(windows))
        {
            if !Path::new(&profile.cwd).join(&script).is_file() {
                return Err(WorkbenchError::invalid(format!(
                    "{script} was not found in the working folder. Create it or correct the profile before reviewing the command."
                )));
            }
        }
        manifest["environmentIdentity"] =
            super::toolchains::environment_identity(Path::new(&profile.cwd), names)?;
    }
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_poppler_and_appimage_mount_do_not_change_the_path_identity() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let identity = |mount: &str| {
            let root = PathBuf::from(format!("/tmp/.mount_{mount}"));
            let poppler = root.join("usr/lib/Pipeline/resources/poppler");
            let path = format!(
                "{}{sep}{}{sep}/usr/bin",
                poppler.display(),
                root.join("usr/bin").display()
            );
            normalized_path(&path, Some(&poppler), Some(&root))
        };
        assert_eq!(identity("AbC123"), identity("XyZ789"));
        assert!(identity("AbC123").starts_with(BUNDLED_POPPLER));
        assert!(identity("AbC123").ends_with("/usr/bin"));
        // Without a bundled folder or a mount, the PATH is the identity.
        assert_eq!(normalized_path("/usr/bin", None, None), "/usr/bin");
    }
}
