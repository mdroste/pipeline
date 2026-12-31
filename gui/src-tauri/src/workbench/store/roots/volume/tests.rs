use super::*;

const TABLE: &str = "\
22 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw
30 22 8:17 / /media/ana/Field\\040data rw shared:9 master:2 - ext4 /dev/sdb1 rw
31 22 0:44 / /media/ana/share rw - cifs //host/old rw,vers=3.0
32 22 0:45 / /media/ana/share rw - cifs //host/new\\040one rw,serverino
bad line
";

#[test]
fn the_deepest_and_last_mount_holds_a_folder() {
    let source = |path: &str| linux::mount(TABLE, Path::new(path)).unwrap().source;
    assert_eq!(source("/home/ana/paper"), "/dev/sda2");
    assert_eq!(source("/media/ana/Field data/paper"), "/dev/sdb1");
    assert_eq!(source("/media/ana/Field database"), "/dev/sda2");
    assert_eq!(source("/media/ana/share/paper"), "//host/new one");
    let mount = linux::mount(TABLE, Path::new("/media/ana/share")).unwrap();
    assert_eq!(
        (mount.kind.as_str(), mount.options.as_str()),
        ("cifs", "rw,serverino")
    );
    assert!(linux::mount("", Path::new("/home")).is_none());
}

#[test]
fn a_share_goes_by_its_address_without_the_account() {
    assert_eq!(share("//ana@host/data").unwrap(), "share://host/data");
    assert_eq!(share("//WORK;ana@host/data").unwrap(), "share://host/data");
    assert_eq!(
        share("host:/export/data").unwrap(),
        "share:host:/export/data"
    );
    assert!(is_share(&share("//host/data").unwrap()));
    assert!(share("").is_none());
}

#[test]
fn a_folder_and_what_is_in_it_are_on_one_volume() {
    let folder = tempfile::tempdir().unwrap();
    let inside = folder.path().join("inside");
    std::fs::create_dir(&inside).unwrap();
    let volume = of(folder.path());
    assert_eq!(of(&inside), volume);
    assert_eq!(
        linux::file_system_id(&inside),
        linux::file_system_id(folder.path())
    );
    #[cfg(target_os = "macos")]
    {
        assert!(volume.unwrap().starts_with("uuid:"));
        // Neither has an identifier, or a mount table here.
        assert!(of(Path::new("/dev")).is_none());
        assert!(linux::of(folder.path()).is_none());
    }
}
