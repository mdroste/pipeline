//! Archive extraction rules for app-owned runtimes.

use super::*;

#[test]
fn python_unpack_rejects_a_link_that_climbs_out_through_another_link() {
    use std::io::Cursor;

    /// A Python archive with the interpreter, the given links, and any files.
    fn archive(path: &Path, files: &[&str], links: &[(&str, &str)]) {
        let encoder = flate2::write::GzEncoder::new(
            std::fs::File::create(path).unwrap(),
            flate2::Compression::default(),
        );
        let mut builder = tar::Builder::new(encoder);
        for name in std::iter::once(&"python/bin/python3.12").chain(files) {
            let mut header = tar::Header::new_gnu();
            header.set_size(4);
            header.set_mode(0o755);
            header.set_entry_type(tar::EntryType::Regular);
            header.set_cksum();
            builder
                .append_data(&mut header, name, Cursor::new(b"file"))
                .unwrap();
        }
        for (name, target) in links {
            let mut link = tar::Header::new_gnu();
            link.set_size(0);
            link.set_mode(0o777);
            link.set_entry_type(tar::EntryType::Symlink);
            link.set_link_name(target).unwrap();
            link.set_cksum();
            builder
                .append_data(&mut link, name, Cursor::new(Vec::<u8>::new()))
                .unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap();
    }

    let temp = tempfile::tempdir().unwrap();
    // The links a real standalone Python ships unpack as before.
    let safe = temp.path().join("safe.tar.gz");
    archive(
        &safe,
        &["python/share/terminfo/78/xterm"],
        &[
            ("python/bin/python3", "python3.12"),
            ("python/bin/python", "python3"),
            ("python/share/terminfo/x/xterm", "../78/xterm"),
        ],
    );
    let unpacked = temp.path().join("safe");
    let python = unpack_python_archive(&safe, &unpacked).unwrap();
    assert_eq!(std::fs::read(&python).unwrap(), b"file");
    assert_eq!(
        std::fs::read(unpacked.join("python/share/terminfo/x/xterm")).unwrap(),
        b"file"
    );

    // Each target passes the lexical check, but `e` resolves to the folder
    // above the install root once `a/b/l` exists.
    let unsafe_archive = temp.path().join("unsafe.tar.gz");
    archive(
        &unsafe_archive,
        &["a/b/keep"],
        &[
            ("python/bin/python3", "python3.12"),
            ("a/b/l", "../.."),
            ("e", "a/b/l/.."),
        ],
    );
    let error = unpack_python_archive(&unsafe_archive, &temp.path().join("unsafe")).unwrap_err();
    assert!(error.contains("Unsafe symlink target"), "{error}");
}
