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
/// is taken at its word. On one that invents them every file looks like a
/// program, so the contents decide, and a name with no extension still counts,
/// because macOS treats such a file as a program there and runs it in a terminal.
pub fn marked_as_program(path: &str, file: &std::fs::File) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileExt as _, PermissionsExt as _};
        if file.metadata()?.permissions().mode() & 0o111 == 0 {
            return Ok(false);
        }
        if crate::safety::volume_keeps_permissions(file) {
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
        "app"
            | "appimage"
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
            | "gadget"
            | "hta"
            | "img"
            | "inetloc"
            | "inf"
            | "iso"
            | "jar"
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
            | "webloc"
            | "workflow"
            | "ws"
            | "wsc"
            | "wsf"
            | "wsh"
            | "zsh"
    ) || (cfg!(windows) && extension == "js")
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
        c.arg("-R").arg(path);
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
    // returns. Keep it in the system temporary folder for that app.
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
    let folder = builder.tempdir()?;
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
mod tests {
    #[test]
    fn trusted_openers_use_native_operands_without_shell_interpolation() {
        use super::trusted_open_command;
        use std::path::Path;
        let path = Path::new("/tmp/résultats with spaces/report.html");
        let linux = trusted_open_command(path, "linux");
        assert_eq!(linux.get_program(), "xdg-open");
        assert_eq!(linux.get_args().collect::<Vec<_>>(), vec![path.as_os_str()]);
        let mac = trusted_open_command(path, "macos");
        assert_eq!(
            mac.get_args().collect::<Vec<_>>(),
            vec![std::ffi::OsStr::new("--"), path.as_os_str()]
        );
        for (path, expected) in [
            (r"\\?\C:\Research data\José", r"C:\Research data\José"),
            (r"\\?\UNC\server\share\Research", r"\\server\share\Research"),
        ] {
            let windows = trusted_open_command(Path::new(path), "windows");
            assert_eq!(windows.get_program(), "explorer");
            assert_eq!(
                windows.get_args().collect::<Vec<_>>(),
                vec![std::ffi::OsStr::new(expected)]
            );
        }
    }

    use super::{
        check_openable, has_extension, runnable_by_system, select_argument, starts_like_program,
    };
    #[test]
    fn scripts_a_platform_would_run_are_recognized() {
        for path in [
            "macro.vb",
            "explorer.scf",
            "help.chm",
            "update.msu",
            "setup.appx",
            "profile.mobileconfig",
            "help.sct",
            "script.wsc",
            "scrap.shb",
            "scrap.shs",
            "driver.inf",
            "setup.appxbundle",
            "setup.msixbundle",
            "fix.diagcab",
            "panel.settingcontent-ms",
            "folder.library-ms",
            "disk.iso",
            "disk.img",
            "disk.vhd",
            "disk.vhdx",
        ] {
            assert!(runnable_by_system(path), "{path}");
        }
        for path in [
            "analysis.py",
            "gui.pyw",
            "cache.pyc",
            "cache.pyo",
            "app.pyz",
            "gui.pyzw",
        ] {
            assert_eq!(
                runnable_by_system(path),
                cfg!(any(windows, target_os = "macos")),
                "{path}"
            );
        }
    }

    #[test]
    fn opening_refuses_a_program_by_its_name_or_its_permission_bits() {
        assert!(check_openable("paper.pdf", false).is_ok());
        assert!(check_openable("results", false).is_ok());
        let marked = check_openable("results", true).unwrap_err();
        let by_type = check_openable("run.bat", false).unwrap_err();
        assert_eq!(check_openable("setup.jar", false).unwrap_err(), by_type);
        // Each action reaches these, and most of them don't ask to run anything.
        for refusal in [marked, by_type] {
            assert!(refusal.contains("Reveal its folder"), "{refusal}");
            assert!(
                !refusal.to_lowercase().contains("will not run"),
                "{refusal}"
            );
        }
    }

    #[test]
    fn an_explicit_app_receives_a_writable_copy_with_the_original_name() {
        let source = tempfile::tempdir().unwrap();
        let original = source.path().join("estimate model.do");
        std::fs::write(&original, b"summarize outcome\n").unwrap();
        let bytes = std::fs::read(&original).unwrap();
        let (folder, copy) = super::stage_editable_copy(&original, &bytes).unwrap();
        assert_eq!(copy, folder.path().join("estimate model.do"));
        assert_eq!(std::fs::read(&copy).unwrap(), bytes);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                folder.path().metadata().unwrap().permissions().mode() & 0o077,
                0
            );
            assert_eq!(copy.metadata().unwrap().permissions().mode() & 0o111, 0);
        }
        std::fs::write(&copy, b"describe outcome\n").unwrap();
        assert_eq!(std::fs::read(&original).unwrap(), bytes);
    }

    #[test]
    fn explorer_gets_one_selection_with_only_the_path_quoted() {
        assert_eq!(
            select_argument(r"C:\Users\Ada Lovelace\paper\main.tex"),
            r#"/select,"C:\Users\Ada Lovelace\paper\main.tex""#
        );
    }

    /// Names as macOS's own type lookup read them on an exFAT volume.
    #[test]
    fn a_name_has_an_extension_where_the_system_finds_one() {
        for path in [
            "main.tex",
            "paper/report.2024",
            "two.parts.q9",
            "a.b-c",
            "a.b_c",
            "a.\u{4e2d}\u{6587}",
        ] {
            assert!(has_extension(path), "{path}");
        }
        for path in [
            "results",
            "paper/results",
            "a.b/results",
            ".bashrc",
            "..x",
            "v1. final",
            "a.b c",
            "trail.",
            "a. ",
        ] {
            assert!(!has_extension(path), "{path}");
        }
    }

    #[test]
    fn the_start_of_a_file_shows_each_kind_of_program() {
        for start in [
            b"#!/b".as_slice(),
            b"#!",
            b"MZ\x90\0",
            b"\x7fELF",
            b"\xfe\xed\xfa\xce",
            b"\xfe\xed\xfa\xcf",
            b"\xce\xfa\xed\xfe",
            b"\xcf\xfa\xed\xfe",
            b"\xca\xfe\xba\xbe",
            b"\xca\xfe\xba\xbf",
            b"\xbe\xba\xfe\xca",
        ] {
            assert!(starts_like_program(start), "{start:?}");
        }
        for start in [
            b"%PDF".as_slice(),
            b"\\doc",
            b"PK\x03\x04",
            b"\x89PNG",
            b"",
            b"#",
            b"a,b\n",
        ] {
            assert!(!starts_like_program(start), "{start:?}");
        }
    }

    /// Set `TMPDIR` to a folder on an exFAT drive to run this on one: the
    /// ordinary files there carry the bit, and only the program is refused.
    #[cfg(unix)]
    #[test]
    fn this_volume_refuses_real_programs_and_opens_ordinary_files() {
        use super::marked_as_program;
        use std::os::unix::fs::PermissionsExt as _;
        let temp = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8], mode: u32| {
            let path = temp.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            std::fs::File::open(path).unwrap()
        };
        let marked = |name: &str, file: &std::fs::File| marked_as_program(name, file).unwrap();

        let plain = write("paper.pdf", b"%PDF-1.7", 0o644);
        let keeps = crate::safety::volume_keeps_permissions(&plain);
        assert!(!marked("paper.pdf", &plain));
        let notes = write("notes.txt", b"a note", 0o755);
        assert_eq!(marked("notes.txt", &notes), keeps);

        let program = std::fs::read("/bin/sh").unwrap();
        let named = write("table.csv", &program, 0o755);
        assert!(marked("table.csv", &named));
        let script = write("report.dat", b"#!/bin/sh\n", 0o755);
        assert!(marked("report.dat", &script));
        let bare = write("results", b"rm -rf output\n", 0o755);
        assert!(marked("results", &bare));
    }

    #[test]
    fn programs_are_recognized_in_any_case_and_with_trailing_dots() {
        for path in [
            "run.command",
            "a/b/Setup.EXE",
            "evil.bat.",
            "share.webloc",
            "launch.sh",
            "notes.pdf.app",
        ] {
            assert!(runnable_by_system(path), "{path}");
        }
        for path in ["paper.pdf", "figure.png", "main.tex", "command", "data.csv"] {
            assert!(!runnable_by_system(path), "{path}");
        }
    }
}
