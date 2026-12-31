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
        "portal.website",
        "setup.appinstaller",
        "launch.jnlp",
        "server.rdp",
        "addin.xll",
        "addin.wll",
        "hotkeys.ahk",
        "share.afploc",
        "share.ftploc",
        "screen.vncloc",
        "app.flatpakref",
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
    for path in ["page.js", "page.php", "clean.pl", "clean.rb", "plot.tcl"] {
        assert_eq!(runnable_by_system(path), cfg!(windows), "{path}");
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
    assert!(copy.starts_with(crate::private_temp::kept().unwrap()));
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
    refuses_real_programs_and_opens_ordinary_files(false);
}

/// A Windows drive that Linux mounts through FUSE: its files all carry the bit,
/// and nothing but the names and contents tells the programs apart.
#[cfg(unix)]
#[test]
fn a_volume_that_passes_on_invented_bits_still_refuses_real_programs() {
    refuses_real_programs_and_opens_ordinary_files(true);
}

#[cfg(unix)]
fn refuses_real_programs_and_opens_ordinary_files(relayed: bool) {
    use super::marked_as_program;
    use std::os::unix::fs::PermissionsExt as _;
    let temp = tempfile::tempdir().unwrap();
    let write = |name: &str, bytes: &[u8], mode: u32| {
        let path = temp.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        std::fs::File::open(path).unwrap()
    };
    let marked = |name: &str, file: &std::fs::File| {
        crate::safety::simulate_relayed_permissions(relayed);
        let marked = marked_as_program(name, file);
        crate::safety::simulate_relayed_permissions(false);
        marked.unwrap()
    };

    let plain = write("paper.pdf", b"%PDF-1.7", 0o644);
    let keeps = !relayed
        && crate::safety::volume_keeps_permissions(&plain)
        && !crate::safety::volume_relays_permissions(&plain);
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
