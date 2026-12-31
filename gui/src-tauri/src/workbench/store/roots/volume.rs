//! Which volume a folder is on, in words that stay the same when it is mounted
//! again: the volume's own identifier, or the address of a network share.
//!
//! `None` where that can't be told, and where the file system makes up a folder's
//! inode number at each mount, such as FAT and exFAT on Linux. A folder there is
//! recognized only while its device number stays the same.

use std::path::Path;

const SHARE: &str = "share:";

pub(super) fn is_share(volume: &str) -> bool {
    volume.starts_with(SHARE)
}

/// The address without the account that mounted it.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn share(address: &str) -> Option<String> {
    let address = match address.strip_prefix("//").map(|rest| rest.split_once('/')) {
        Some(Some((server, folder))) => {
            let server = server.rsplit_once('@').map_or(server, |(_, server)| server);
            format!("//{server}/{folder}")
        }
        _ => address.to_owned(),
    };
    (!address.is_empty()).then(|| format!("{SHARE}{address}"))
}

pub(super) fn of(path: &Path) -> Option<String> {
    #[cfg(all(test, unix))]
    if let Some(volume) = super::test_drive::volume() {
        return volume;
    }
    #[cfg(target_os = "macos")]
    {
        macos::of(path)
    }
    #[cfg(target_os = "linux")]
    {
        linux::of(path)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = path;
        None
    }
}

#[cfg(unix)]
fn c_path(path: &Path) -> Option<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt as _;
    std::ffi::CString::new(path.as_os_str().as_bytes()).ok()
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{c_path, share};
    use std::ffi::CStr;
    use std::mem::MaybeUninit;
    use std::path::Path;

    /// The layout `getattrlist` answers in: its length, then what was asked for.
    #[repr(C, packed)]
    struct Answer {
        length: u32,
        uuid: [u8; 16],
    }

    pub(super) fn of(path: &Path) -> Option<String> {
        let path = c_path(path)?;
        let mut mount = MaybeUninit::<libc::statfs>::uninit();
        // SAFETY: the path is NUL-terminated and the buffer valid for this call.
        if unsafe { libc::statfs(path.as_ptr(), mount.as_mut_ptr()) } != 0 {
            return None;
        }
        // SAFETY: statfs succeeded, so the buffer is initialized, and the kernel
        // ends each of its names with a NUL.
        let mount = unsafe { mount.assume_init() };
        let (kind, source) = unsafe {
            (
                CStr::from_ptr(mount.f_fstypename.as_ptr()),
                CStr::from_ptr(mount.f_mntfromname.as_ptr()),
            )
        };
        if matches!(kind.to_bytes(), b"smbfs" | b"nfs" | b"afpfs") {
            return share(source.to_str().ok()?);
        }
        uuid(&mount)
    }

    /// A volume answers this only for the folder it is mounted on.
    fn uuid(mount: &libc::statfs) -> Option<String> {
        // SAFETY: an all-zero attribute list is a valid one that asks for nothing.
        let mut wanted: libc::attrlist = unsafe { std::mem::zeroed() };
        wanted.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        wanted.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID;
        let mut answer = Answer {
            length: 0,
            uuid: [0; 16],
        };
        let size = std::mem::size_of::<Answer>();
        // SAFETY: both structures outlive the call, and `size` bounds the answer.
        let read = unsafe {
            libc::getattrlist(
                mount.f_mntonname.as_ptr(),
                (&raw mut wanted).cast(),
                (&raw mut answer).cast(),
                size,
                0,
            )
        };
        let (length, uuid) = (answer.length, answer.uuid);
        (read == 0 && length as usize == size && uuid != [0; 16]).then(|| {
            let digits: String = uuid.iter().map(|byte| format!("{byte:02x}")).collect();
            format!("uuid:{digits}")
        })
    }
}

/// Also built for tests on a Mac, so that a mistake here shows without a Linux
/// computer.
#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
mod linux {
    use super::{c_path, share};
    use std::mem::MaybeUninit;
    use std::path::Path;

    pub(super) fn of(path: &Path) -> Option<String> {
        let table = std::fs::read("/proc/self/mountinfo").ok()?;
        let mount = mount(&String::from_utf8_lossy(&table), path)?;
        match mount.kind.as_str() {
            // Each takes this from its own identifier. Btrfs numbers the files of
            // each subvolume separately, and mixes the subvolume in.
            "ext2" | "ext3" | "ext4" | "btrfs" | "zfs" => file_system_id(path),
            // These give the device number there instead.
            "xfs" | "f2fs" | "ntfs3" => uuid(Path::new(&mount.source)),
            "nfs" | "nfs4" => share(&mount.source),
            // Without this option the inode numbers are not the server's.
            "cifs" | "smb3" if mount.options.split(',').any(|o| o == "serverino") => {
                share(&mount.source)
            }
            _ => None,
        }
    }

    #[derive(Debug, PartialEq)]
    pub(super) struct Mount {
        pub(super) kind: String,
        pub(super) source: String,
        pub(super) options: String,
    }

    /// The mount that holds `path`: the deepest one, and of several at one place
    /// the last, which hides the others.
    pub(super) fn mount(table: &str, path: &Path) -> Option<Mount> {
        let mut found: Option<(usize, Mount)> = None;
        for line in table.lines() {
            let Some((place, about)) = line.split_once(" - ") else {
                continue;
            };
            let Some(point) = place.split(' ').nth(4).map(unescaped) else {
                continue;
            };
            let about: Vec<_> = about.splitn(3, ' ').collect();
            let [kind, source, options] = about[..] else {
                continue;
            };
            let depth = point.len();
            if path.starts_with(&point) && found.as_ref().is_none_or(|(best, _)| depth >= *best) {
                let mount = Mount {
                    kind: kind.into(),
                    source: unescaped(source),
                    options: options.into(),
                };
                found = Some((depth, mount));
            }
        }
        found.map(|(_, mount)| mount)
    }

    /// The table writes a space, tab, line break and backslash as `\ooo`.
    fn unescaped(field: &str) -> String {
        [
            ("\\040", " "),
            ("\\011", "\t"),
            ("\\012", "\n"),
            ("\\134", "\\"),
        ]
        .iter()
        .fold(field.to_owned(), |text, (code, character)| {
            text.replace(code, character)
        })
    }

    pub(super) fn file_system_id(path: &Path) -> Option<String> {
        let path = c_path(path)?;
        let mut answer = MaybeUninit::<libc::statvfs>::uninit();
        // SAFETY: the path is NUL-terminated and the buffer valid for this call.
        if unsafe { libc::statvfs(path.as_ptr(), answer.as_mut_ptr()) } != 0 {
            return None;
        }
        // SAFETY: statvfs succeeded, so the buffer is initialized.
        let id = unsafe { answer.assume_init() }.f_fsid;
        (id != 0).then(|| format!("fsid:{id:x}"))
    }

    fn uuid(device: &Path) -> Option<String> {
        let device = device.canonicalize().ok()?;
        std::fs::read_dir("/dev/disk/by-uuid")
            .ok()?
            .flatten()
            .find(|link| link.path().canonicalize().is_ok_and(|to| to == device))
            .map(|link| format!("uuid:{}", link.file_name().to_string_lossy()))
    }
}

#[cfg(all(test, unix))]
mod tests;
