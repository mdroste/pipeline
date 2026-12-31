//! Native presentation helpers, independent of Workspace and Workflow storage.
use std::path::Path;

/// The one check before any file goes to the system's default application, so
/// Files, Reviews, conversation links, and the external editor cannot drift apart.
/// A program must never be one click from running. `path` supplies the name and `executable` comes from
/// the file itself, because an extensionless program opens in a terminal and runs.
pub fn check_openable(path: &str, executable: bool) -> Result<(), &'static str> {
    if executable {
        return Err(
            "This file is marked as a program, so Pipeline won't open it. Reveal its folder \
             to open it yourself.",
        );
    }
    if runnable_by_system(path) {
        return Err(
            "Pipeline doesn't open this type of file in another app, because opening it could \
             run it. Reveal its folder to open it yourself.",
        );
    }
    Ok(())
}

/// Whether the file behind `file`, named by `path`, is a program as far as
/// `check_openable` goes. Windows has no execute bits. A volume that keeps them
/// is taken at its word. On one that invents them, or may be passing on invented
/// ones, every file can look like a program, so the contents decide, and a name
/// with no extension still counts, because macOS treats such a file as a program
/// there and runs it in a terminal.
pub fn marked_as_program(path: &str, file: &std::fs::File) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileExt as _, PermissionsExt as _};
        if file.metadata()?.permissions().mode() & 0o111 == 0 {
            return Ok(false);
        }
        if crate::safety::volume_keeps_permissions(file)
            && !crate::safety::volume_relays_permissions(file)
        {
            return Ok(true);
        }
        let mut start = [0; 4];
        let mut filled = 0;
        while filled < start.len() {
            match file.read_at(&mut start[filled..], filled as u64)? {
                0 => break,
                count => filled += count,
            }
        }
        Ok(!has_extension(path) || starts_like_program(&start[..filled]))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, file);
        Ok(false)
    }
}

/// What macOS counts as an extension: a last dotted part with no space, after a
/// name that is more than dots.
#[cfg(any(unix, test))]
fn has_extension(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !extension.is_empty() && !extension.contains(' ') && !stem.trim_matches('.').is_empty()
    })
}

/// Mach-O (either byte order, and universal), ELF, Windows PE, and `#!` scripts.
#[cfg(any(unix, test))]
fn starts_like_program(start: &[u8]) -> bool {
    start.starts_with(b"#!")
        || start.starts_with(b"MZ")
        || matches!(
            start,
            [0x7f, b'E', b'L', b'F']
                | [0xfe, 0xed, 0xfa, 0xce | 0xcf]
                | [0xce | 0xcf, 0xfa, 0xed, 0xfe]
                | [0xca, 0xfe, 0xba, 0xbe | 0xbf]
                | [0xbe | 0xbf, 0xba, 0xfe, 0xca]
        )
}

/// Whether the system would run this file instead of showing it, whatever its
/// permission bits say.
pub fn runnable_by_system(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name = name.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(
        extension,
        "afploc"
            | "ahk"
            | "app"
            | "appimage"
            | "appinstaller"
            | "appref-ms"
            | "application"
            | "appx"
            | "appxbundle"
            | "bash"
            | "bat"
            | "chm"
            | "cmd"
            | "com"
            | "command"
            | "cpl"
            | "csh"
            | "deb"
            | "desktop"
            | "diagcab"
            | "dmg"
            | "exe"
            | "fileloc"
            | "fish"
            | "flatpakref"
            | "ftploc"
            | "gadget"
            | "hta"
            | "img"
            | "inetloc"
            | "inf"
            | "iso"
            | "jar"
            | "jnlp"
            | "jse"
            | "ksh"
            | "library-ms"
            | "lnk"
            | "mobileconfig"
            | "mpkg"
            | "msc"
            | "msi"
            | "msix"
            | "msixbundle"
            | "msp"
            | "msu"
            | "pif"
            | "pkg"
            | "ps1"
            | "psm1"
            | "rdp"
            | "reg"
            | "rpm"
            | "scf"
            | "scpt"
            | "scptd"
            | "scr"
            | "sct"
            | "settingcontent-ms"
            | "sh"
            | "shb"
            | "shs"
            | "terminal"
            | "tool"
            | "url"
            | "vb"
            | "vbe"
            | "vbs"
            | "vhd"
            | "vhdx"
            | "vncloc"
            | "webloc"
            | "website"
            | "wll"
            | "workflow"
            | "ws"
            | "wsc"
            | "wsf"
            | "wsh"
            | "xll"
            | "zsh"
    )
        // Windows itself runs the first; an installed language runs its own.
        // Elsewhere these open in an editor.
        || (cfg!(windows) && matches!(extension, "js" | "php" | "pl" | "rb" | "tcl"))
        // The python.org installers make these open by running them.
        || (cfg!(any(windows, target_os = "macos"))
            && matches!(extension, "py" | "pyc" | "pyo" | "pyw" | "pyz" | "pyzw"))
}

fn trusted_open_command(path: &Path, platform: &str) -> std::process::Command {
    match platform {
        "macos" => {
            let mut command = std::process::Command::new("open");
            command.arg("--").arg(path);
            command
        }
        "windows" => {
            let mut command = std::process::Command::new("explorer");
            command.arg(crate::external_path::windows_system_path(
                &path.to_string_lossy(),
            ));
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt as _;
                command.creation_flags(0x08000000);
            }
            command
        }
        _ => {
            let mut command = std::process::Command::new("xdg-open");
            command.arg(path);
            command
        }
    }
}

/// Only for an app-resolved directory or an HTML report the app just generated.
/// Arbitrary user files still require `check_openable` at their owning boundary.
/// Return after launch; a desktop association can keep its opener alive until
/// the application closes. Reap it asynchronously without a polling timer.
pub(crate) fn open_trusted_path(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("The system opener requires an absolute path".into());
    }
    let mut child = tokio::process::Command::from(trusted_open_command(path, std::env::consts::OS))
        .spawn()
        .map_err(|error| format!("Could not start the system opener: {error}"))?;
    if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
        return if status.success() {
            Ok(())
        } else {
            Err(format!("The system opener failed ({status})"))
        };
    }
    tokio::spawn(async move {
        match child.wait().await {
            Ok(status) if status.success() => {}
            result => eprintln!("Pipeline system opener did not finish successfully: {result:?}"),
        }
    });
    Ok(())
}

/// Explorer reads `/select,"C:\\a b\\c.tex"` as one option. Rust's own quoting
/// would wrap the option too, and Explorer then opens Documents. A Windows file
/// name can't hold a quote, so this quoting is complete.
#[cfg(any(windows, test))]
fn select_argument(path: &str) -> String {
    format!("/select,\"{path}\"")
}

pub fn reveal(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = std::process::Command::new("/usr/bin/open");
        c.args(["-R", "--"]).arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = std::process::Command::new("explorer.exe");
        use std::os::windows::process::CommandExt as _;
        c.raw_arg(select_argument(
            &crate::external_path::system_path(path).to_string_lossy(),
        ));
        c
    };
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let mut command = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(path));
        c
    };
    let mut child = command
        .spawn()
        .map_err(|e| format!("Could not reveal file: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Only the native application picker supplies `application`. Opening a
/// private writable copy keeps the original and its permissions out of the
/// handoff, even when the chosen application treats the file as a script.
pub fn open_copy_with(application: &Path, name: &Path, bytes: &[u8]) -> Result<(), String> {
    let application = application
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let (folder, copy) = stage_editable_copy(name, bytes).map_err(|error| error.to_string())?;
    launch_with(&application, &copy)?;
    // The chosen application may read or save the copy after the launcher
    // returns, so the copy stays for a few days after its last change.
    let _ = folder.keep();
    Ok(())
}

fn stage_editable_copy(
    source: &Path,
    bytes: &[u8],
) -> std::io::Result<(tempfile::TempDir, std::path::PathBuf)> {
    let name = source
        .file_name()
        .ok_or_else(|| std::io::Error::other("The file has no name"))?;
    let mut builder = tempfile::Builder::new();
    builder.prefix("pipeline-artifact-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let folder = builder.tempdir_in(crate::private_temp::kept()?)?;
    let copy = folder.path().join(name);
    std::fs::write(&copy, bytes)?;
    Ok((folder, copy))
}

#[cfg(target_os = "macos")]
fn launch_with(application: &Path, file: &Path) -> Result<(), String> {
    if !application.is_dir() || !has_named_extension(application, "app") {
        return Err("Choose a macOS application (.app).".into());
    }
    let status = std::process::Command::new("/usr/bin/open")
        .arg("-a")
        .arg(application)
        .arg(file)
        .status()
        .map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("macOS could not open the copy ({status})."))
    }
}

#[cfg(not(target_os = "macos"))]
fn launch_with(application: &Path, file: &Path) -> Result<(), String> {
    let metadata = application.metadata().map_err(|error| error.to_string())?;
    #[cfg(windows)]
    let executable = has_named_extension(application, "exe");
    #[cfg(unix)]
    let executable = {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.permissions().mode() & 0o111 != 0
    };
    if !metadata.is_file() || !executable {
        return Err("Choose an application executable.".into());
    }
    let mut child = std::process::Command::new(application)
        .arg(crate::external_path::system_path(file))
        .current_dir(file.parent().ok_or("The copy has no parent folder.")?)
        .spawn()
        .map_err(|error| error.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
fn has_named_extension(path: &Path, name: &str) -> bool {
    path.extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests;
