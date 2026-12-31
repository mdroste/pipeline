//! Descriptor-relative reads and journalled, no-clobber replacement on Unix
//! and Windows.
use super::{
    err, hash, id, valid_id, WorkbenchError, WorkbenchResult, GENERATED, MAX_FILE, SCRATCH,
};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path};
mod entries;
pub(super) use entries::{EntryKind, EntryStat};
#[cfg(unix)]
mod placement;
#[cfg(windows)]
mod windows;

/// Whether task copies and accepted edits can use journalled replacement here.
pub(super) const REPLACEMENT: bool = cfg!(any(unix, windows));

fn folded(component: &str) -> String {
    component.trim_end_matches(['.', ' ']).to_ascii_lowercase()
}

/// Apply the same conservative policy on case-sensitive and insensitive volumes.
pub(super) fn reserved_component(component: &str) -> bool {
    let name = folded(component);
    name == ".git" || name == SCRATCH || name == GENERATED || name.starts_with(".pipeline-apply-")
}

/// Pipeline's generated inputs. Reserved, but earlier builds treated this folder
/// as project content, so saved records and Git history can name files in it.
pub(super) fn generated_component(component: &str) -> bool {
    folded(component) == GENERATED
}

pub(super) fn relative(value: &str) -> WorkbenchResult<()> {
    well_formed(value, reserved_component)
}

/// `relative`, for a path read from a saved record rather than asked for now.
/// Only the journal and its read-only checks use this, through
/// `SafeRoot::for_records`: nothing new can reach the generated folder this way,
/// because no new record can name it.
pub(super) fn recorded(value: &str) -> WorkbenchResult<()> {
    well_formed(value, |part| {
        reserved_component(part) && !generated_component(part)
    })
}

fn well_formed(value: &str, refused: impl Fn(&str) -> bool) -> WorkbenchResult<()> {
    let p = Path::new(value);
    if value.is_empty()
        || value.len() > 4096
        || value.contains('\\')
        || value.chars().any(char::is_control)
        || value.split('/').any(|part| {
            part.is_empty()
                || part == "."
                || part == ".."
                || (cfg!(windows) && (part.ends_with(['.', ' ']) || part.contains(':')))
        })
        || p.is_absolute()
        || p.components().any(|c| !matches!(c, Component::Normal(_)))
        || value.split('/').any(refused)
    {
        return Err(WorkbenchError::invalid(
            "Choose a normalized relative file path outside Git/task metadata",
        ));
    }
    if let Some(part) = value
        .split('/')
        .find(|part| cfg!(windows) && device_name(part))
    {
        return Err(WorkbenchError::invalid(format!(
            "Windows reserves the name {part}. Choose another name."
        )));
    }
    Ok(())
}
/// Windows opens these names as devices whatever their extension, so a file
/// made under one directly (as Pipeline's handle-relative creates would) is
/// one Explorer, Git and most editors cannot open or delete.
fn device_name(part: &str) -> bool {
    let stem = part
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}
pub(super) fn executable(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}
pub(super) struct SafeRoot {
    directory: fs::File,
    /// Whether paths come from saved records. See `recorded`.
    records: bool,
}
/// Whether this is an online-only cloud file, which the sync client downloads
/// as soon as something reads it.
pub(super) fn online_only(metadata: &fs::Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        metadata.st_flags() & entries::SF_DATALESS != 0
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & windows::ONLINE_ONLY != 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = metadata;
        false
    }
}
pub(super) fn ensure_available(file: &fs::File) -> WorkbenchResult<()> {
    #[cfg(windows)]
    {
        if online_only(&file.metadata().map_err(err)?) {
            return Err(WorkbenchError::invalid(
                "This cloud file is not available locally. Make it available offline and retry.",
            ));
        }
    }
    #[cfg(not(windows))]
    let _ = file;
    Ok(())
}
impl SafeRoot {
    /// A root for the paths in saved records. The file tools use `open`.
    pub(super) fn for_records(root: &Path) -> WorkbenchResult<Self> {
        Ok(Self {
            records: true,
            ..Self::open(root)?
        })
    }
    fn checked(&self, path: &str) -> WorkbenchResult<()> {
        if self.records {
            recorded(path)
        } else {
            relative(path)
        }
    }
    pub(super) fn open(root: &Path) -> WorkbenchResult<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let directory = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
                .open(root)
                .map_err(err)?;
            Ok(Self {
                directory,
                records: false,
            })
        }
        #[cfg(windows)]
        {
            Ok(Self {
                directory: windows::open_root(root).map_err(err)?,
                records: false,
            })
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = root;
            Err(WorkbenchError::invalid(
                "Scoped file access is unsupported on this platform",
            ))
        }
    }
    #[cfg(unix)]
    fn parent(&self, path: &str, create: bool) -> WorkbenchResult<(fs::File, std::ffi::CString)> {
        use std::os::fd::{AsRawFd, FromRawFd};
        self.checked(path)?;
        let mut directory = self.directory.try_clone().map_err(err)?;
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            let name = std::ffi::CString::new(part).map_err(err)?;
            if parts.peek().is_none() {
                return Ok((directory, name));
            }
            if create {
                // The umask decides, as for any folder the researcher makes.
                let result = unsafe { libc::mkdirat(directory.as_raw_fd(), name.as_ptr(), 0o777) };
                if result != 0
                    && std::io::Error::last_os_error().kind() != std::io::ErrorKind::AlreadyExists
                {
                    return Err(err(std::io::Error::last_os_error()));
                }
            }
            let fd = unsafe {
                libc::openat(
                    directory.as_raw_fd(),
                    name.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
            };
            if fd < 0 {
                let e = std::io::Error::last_os_error();
                let mut error = err(&e);
                if e.kind() == std::io::ErrorKind::NotFound {
                    error.code = "file_missing".into();
                }
                return Err(error);
            }
            // SAFETY: openat returned a new owned descriptor.
            directory = unsafe { fs::File::from_raw_fd(fd) };
        }
        Err(WorkbenchError::invalid("Empty file path"))
    }
    #[cfg(unix)]
    fn open_name(directory: &fs::File, name: &std::ffi::CStr) -> WorkbenchResult<Option<fs::File>> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let fd = unsafe {
            libc::openat(
                directory.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            let e = std::io::Error::last_os_error();
            return if e.kind() == std::io::ErrorKind::NotFound {
                Ok(None)
            } else {
                Err(err(e))
            };
        }
        let f = unsafe { fs::File::from_raw_fd(fd) };
        let metadata = f.metadata().map_err(err)?;
        if !metadata.is_file() || metadata.len() > MAX_FILE {
            return Err(WorkbenchError::invalid(
                "Only bounded regular files can be captured",
            ));
        }
        Ok(Some(f))
    }
    #[cfg(unix)]
    fn read_name(directory: &fs::File, name: &std::ffi::CStr) -> WorkbenchResult<Option<Vec<u8>>> {
        let Some(mut f) = Self::open_name(directory, name)? else {
            return Ok(None);
        };
        let before = f.metadata().map_err(err)?;
        let mut bytes = Vec::new();
        Read::by_ref(&mut f)
            .take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(err)?;
        let after = f.metadata().map_err(err)?;
        if before.len() != after.len()
            || before.modified().ok() != after.modified().ok()
            || bytes.len() as u64 != before.len()
        {
            return Err(WorkbenchError::conflict(
                "File changed while being read; retry when synchronization finishes",
            ));
        }
        if bytes.len() as u64 > MAX_FILE {
            return Err(WorkbenchError::invalid("File grew beyond capture limit"));
        }
        Ok(Some(bytes))
    }
    pub(super) fn optional_read(&self, path: &str) -> WorkbenchResult<Option<Vec<u8>>> {
        #[cfg(unix)]
        {
            let (directory, name) = match self.parent(path, false) {
                Ok(pair) => pair,
                Err(e) if e.code == "file_missing" => return Ok(None),
                Err(e) => return Err(e),
            };
            Self::read_name(&directory, &name)
        }
        #[cfg(windows)]
        {
            self.checked(path)?;
            let mut f = match windows::open_relative(&self.directory, path, self.records) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(err(e)),
            };
            let mut bytes = Vec::new();
            let before = f.metadata().map_err(err)?;
            if before.len() > MAX_FILE {
                return Err(WorkbenchError::invalid("File exceeds capture limit"));
            }
            ensure_available(&f)?;
            Read::by_ref(&mut f)
                .take(MAX_FILE + 1)
                .read_to_end(&mut bytes)
                .map_err(err)?;
            let after = f.metadata().map_err(err)?;
            if bytes.len() as u64 > MAX_FILE {
                return Err(WorkbenchError::invalid("File exceeds capture limit"));
            }
            if before.len() != after.len()
                || before.modified().ok() != after.modified().ok()
                || bytes.len() as u64 != before.len()
            {
                return Err(WorkbenchError::conflict(
                    "File changed while being read; retry when synchronization finishes",
                ));
            }
            Ok(Some(bytes))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = path;
            Err(WorkbenchError::invalid(
                "Scoped file access is unsupported on this platform",
            ))
        }
    }
    pub(super) fn executable(&self, path: &str) -> WorkbenchResult<bool> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let (directory, name) = match self.parent(path, false) {
                Ok(pair) => pair,
                Err(e) if e.code == "file_missing" => return Ok(false),
                Err(e) => return Err(e),
            };
            let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
            if unsafe {
                libc::fstatat(
                    directory.as_raw_fd(),
                    name.as_ptr(),
                    metadata.as_mut_ptr(),
                    libc::AT_SYMLINK_NOFOLLOW,
                )
            } != 0
            {
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::NotFound {
                    return Ok(false);
                }
                return Err(err(error));
            }
            let metadata = unsafe { metadata.assume_init() };
            if metadata.st_mode & libc::S_IFMT != libc::S_IFREG {
                return Err(WorkbenchError::invalid("Only regular files are supported"));
            }
            Ok(metadata.st_mode & 0o111 != 0)
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            Ok(false)
        }
    }
    pub(super) fn read(&self, path: &str) -> WorkbenchResult<Vec<u8>> {
        self.optional_read(path)?
            .ok_or_else(|| WorkbenchError::invalid(format!("Missing file: {path}")))
    }
    /// Journal must be durable before calling this function. The claim is retained
    /// until the whole application is finalized, including when any later file fails.
    pub(super) fn replace(
        &self,
        path: &str,
        expected: Option<&str>,
        expected_executable: bool,
        bytes: Option<&[u8]>,
        is_executable: bool,
        claim: &str,
    ) -> WorkbenchResult<()> {
        #[cfg(unix)]
        {
            use std::os::fd::{AsRawFd, FromRawFd};
            valid_id(claim)?;
            let (directory, name) = self.parent(path, bytes.is_some())?;
            let claim_name =
                std::ffi::CString::new(format!(".pipeline-apply-{claim}")).map_err(err)?;
            if Self::read_name(&directory, &claim_name)?.is_some() {
                return Err(WorkbenchError::conflict(
                    "This application has an existing recovery file; recover it first",
                ));
            }
            if self.executable(path)? != expected_executable {
                return Err(WorkbenchError::conflict(
                    "File permissions changed during the task",
                ));
            }
            let mut original = None;
            if let Some(expected) = expected {
                // Verify before claiming, then again after the rename. An editor
                // racing either check cannot have its replacement overwritten.
                if Self::read_name(&directory, &name)?
                    .as_deref()
                    .map(hash)
                    .as_deref()
                    != Some(expected)
                {
                    return Err(WorkbenchError::conflict(format!(
                        "External change detected: {path}"
                    )));
                }
                let result = unsafe {
                    libc::renameat(
                        directory.as_raw_fd(),
                        name.as_ptr(),
                        directory.as_raw_fd(),
                        claim_name.as_ptr(),
                    )
                };
                if result != 0 {
                    return Err(err(std::io::Error::last_os_error()));
                }
                crate::safety::sync_landed(&directory);
                original = Self::open_name(&directory, &claim_name)?;
                let mut claimed = Vec::new();
                if let Some(source) = original.as_ref() {
                    source
                        .take(MAX_FILE + 1)
                        .read_to_end(&mut claimed)
                        .map_err(err)?;
                }
                if original.is_none() || hash(&claimed) != expected {
                    let _ = Self::restore_claim(&directory, &name, &claim_name);
                    return Err(WorkbenchError::conflict(format!(
                        "File changed while being accepted: {path}; recovery retained"
                    )));
                }
            } else if Self::read_name(&directory, &name)?.is_some() {
                return Err(WorkbenchError::conflict(format!(
                    "A new file already exists: {path}"
                )));
            }
            if let Some(bytes) = bytes {
                use std::os::unix::fs::PermissionsExt;
                let original_mode = match original.as_ref() {
                    Some(source) => source.metadata().map_err(err)?.permissions().mode() & 0o777,
                    None => 0o644,
                };
                let new_mode = (original_mode & 0o666)
                    | if is_executable {
                        if original_mode & 0o111 != 0 {
                            original_mode & 0o111
                        } else {
                            0o100
                        }
                    } else {
                        0
                    };
                let temporary = std::ffi::CString::new(format!(".pipeline-apply-{}", id("write")?))
                    .map_err(err)?;
                let fd = unsafe {
                    libc::openat(
                        directory.as_raw_fd(),
                        temporary.as_ptr(),
                        libc::O_CREAT
                            | libc::O_EXCL
                            | libc::O_WRONLY
                            | libc::O_NOFOLLOW
                            | libc::O_CLOEXEC,
                        new_mode,
                    )
                };
                if fd < 0 {
                    return Err(err(std::io::Error::last_os_error()));
                }
                let mut file = unsafe { fs::File::from_raw_fd(fd) };
                let prepare = (|| -> WorkbenchResult<()> {
                    file.write_all(bytes).map_err(err)?;
                    if let Some(source) = original.as_ref() {
                        #[cfg(target_os = "macos")]
                        if unsafe {
                            libc::fcopyfile(
                                source.as_raw_fd(),
                                file.as_raw_fd(),
                                std::ptr::null_mut(),
                                libc::COPYFILE_ACL | libc::COPYFILE_XATTR,
                            )
                        } != 0
                        {
                            return Err(err(std::io::Error::last_os_error()));
                        }
                        #[cfg(target_os = "linux")]
                        {
                            use xattr::FileExt;
                            for name in source.list_xattr().map_err(err)? {
                                use std::os::unix::ffi::OsStrExt;
                                if name.as_bytes().starts_with(b"user.")
                                    || name == "system.posix_acl_access"
                                {
                                    if let Some(value) = source.get_xattr(&name).map_err(err)? {
                                        file.set_xattr(&name, &value).map_err(err)?;
                                    }
                                }
                            }
                        }
                        // Creation respects umask; a replacement keeps the existing mode.
                        if crate::safety::volume_keeps_permissions(source) {
                            file.set_permissions(fs::Permissions::from_mode(new_mode))
                                .map_err(err)?;
                        }
                    }
                    crate::safety::sync_file(&file).map_err(err)
                })();
                if let Err(error) = prepare {
                    unsafe { libc::unlinkat(directory.as_raw_fd(), temporary.as_ptr(), 0) };
                    return Err(error);
                }
                let placed = placement::move_no_clobber(&directory, &temporary, &name);
                unsafe { libc::unlinkat(directory.as_raw_fd(), temporary.as_ptr(), 0) };
                match placed {
                    Ok(()) => (),
                    Err(error) if placement::unsupported(&error) => {
                        return Err(WorkbenchError::conflict(format!("The drive holding this project cannot place {path} without risking an overwrite: {error}. Nothing was overwritten. Move the project to another drive, then recover this change.")));
                    }
                    Err(error) => {
                        return Err(WorkbenchError::conflict(format!("Could not place {path} without overwriting another edit: {error}. Recover this application.")));
                    }
                }
            }
            crate::safety::sync_landed(&directory);
            Ok(())
        }
        #[cfg(windows)]
        {
            valid_id(claim)?;
            let (directory, name) = self.windows_parent(path, bytes.is_some())?;
            let claim_name = format!(".pipeline-apply-{claim}");
            if windows::exists(&directory, &claim_name).map_err(err)? {
                return Err(WorkbenchError::conflict(
                    "This application has an existing recovery file; recover it first",
                ));
            }
            // Windows files carry no executable bit, so a recorded one cannot match.
            if expected_executable {
                return Err(WorkbenchError::conflict(
                    "File permissions changed during the task",
                ));
            }
            let _ = is_executable;
            let mut attributes = 0;
            if let Some(expected) = expected {
                // The exclusive handle admits no writer from this check through
                // the rename, so the claimed bytes are the verified bytes.
                let external =
                    || WorkbenchError::conflict(format!("External change detected: {path}"));
                let mut original = self
                    .windows_open(&directory, name, false)?
                    .ok_or_else(external)?;
                if hash(&Self::windows_bytes(&mut original)?) != expected {
                    return Err(external());
                }
                attributes = windows::attributes(&original).map_err(err)?;
                windows::rename_new(&original, &claim_name).map_err(err)?;
            } else if windows::exists(&directory, name).map_err(err)? {
                return Err(WorkbenchError::conflict(format!(
                    "A new file already exists: {path}"
                )));
            }
            if let Some(bytes) = bytes {
                let temporary = format!(".pipeline-apply-{}", id("write")?);
                let mut file = windows::create_new(&directory, &temporary).map_err(err)?;
                let placed = file
                    .write_all(bytes)
                    .and_then(|()| crate::safety::sync_file(&file))
                    .and_then(|()| windows::rename_new(&file, name));
                if let Err(placement_error) = placed {
                    let _ = windows::delete(&file);
                    return Err(WorkbenchError::conflict(format!("Could not place {path} without overwriting another edit: {placement_error}. Recover this application.")));
                }
                // The new content is in place whether or not the drive keeps these.
                let _ = windows::set_attributes(&file, attributes);
            }
            Ok(())
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (
                path,
                expected,
                expected_executable,
                bytes,
                is_executable,
                claim,
            );
            Err(WorkbenchError::invalid(
                "Journalled file acceptance is not yet qualified on this platform",
            ))
        }
    }
    #[cfg(windows)]
    fn windows_parent<'a>(
        &self,
        path: &'a str,
        create: bool,
    ) -> WorkbenchResult<(fs::File, &'a str)> {
        self.checked(path)?;
        windows::open_parent(&self.directory, path, create, self.records).map_err(|e| {
            let missing = e.kind() == std::io::ErrorKind::NotFound;
            let mut error = err(&e);
            if missing {
                error.code = "file_missing".into();
            }
            error
        })
    }
    #[cfg(windows)]
    fn windows_open(
        &self,
        directory: &fs::File,
        name: &str,
        internal: bool,
    ) -> WorkbenchResult<Option<fs::File>> {
        use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
        match windows::open_exclusive(directory, name, internal, self.records) {
            Ok(file) => Ok(Some(file)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e)
                if e.raw_os_error().is_some_and(|code| {
                    [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION].contains(&(code as u32))
                }) =>
            {
                Err(WorkbenchError::conflict(
                    "A file in this change is open in another program; close it and try again",
                ))
            }
            Err(e) => Err(err(e)),
        }
    }
    /// Refuses a file another program holds open, before anything is journalled
    /// or moved. On Windows such a file cannot be replaced; elsewhere this
    /// checks nothing. A missing file passes: replace reports it.
    pub(super) fn ensure_not_open(&self, path: &str) -> WorkbenchResult<()> {
        #[cfg(windows)]
        {
            let (directory, name) = match self.windows_parent(path, false) {
                Ok(pair) => pair,
                Err(e) if e.code == "file_missing" => return Ok(()),
                Err(e) => return Err(e),
            };
            self.windows_open(&directory, name, false)
                .map_err(|mut error| {
                    if error.message.contains("open in another program") {
                        error.message =
                            format!("{path} is open in another program; close it and try again");
                    }
                    error
                })
                .map(drop)
        }
        #[cfg(not(windows))]
        {
            let _ = path;
            Ok(())
        }
    }
    #[cfg(windows)]
    fn windows_bytes(file: &mut fs::File) -> WorkbenchResult<Vec<u8>> {
        let mut bytes = Vec::new();
        Read::by_ref(file)
            .take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(err)?;
        if bytes.len() as u64 > MAX_FILE {
            return Err(WorkbenchError::invalid("File exceeds capture limit"));
        }
        Ok(bytes)
    }
    #[cfg(unix)]
    fn restore_claim(
        directory: &fs::File,
        name: &std::ffi::CStr,
        claim: &std::ffi::CStr,
    ) -> WorkbenchResult<()> {
        placement::move_no_clobber(directory, claim, name).map_err(|_| {
            WorkbenchError::conflict(
                "An external file prevents recovery; original remains in the recovery file",
            )
        })?;
        crate::safety::sync_landed(directory);
        Ok(())
    }
    pub(super) fn recover_claim(&self, path: &str, claim: &str) -> WorkbenchResult<bool> {
        #[cfg(unix)]
        {
            valid_id(claim)?;
            let (directory, name) = match self.parent(path, false) {
                Ok(pair) => pair,
                Err(e) if e.code == "file_missing" => return Ok(false),
                Err(e) => return Err(e),
            };
            let claim = std::ffi::CString::new(format!(".pipeline-apply-{claim}")).map_err(err)?;
            if Self::read_name(&directory, &claim)?.is_some()
                && Self::read_name(&directory, &name)?.is_none()
            {
                Self::restore_claim(&directory, &name, &claim)?;
                return Ok(true);
            }
            Ok(false)
        }
        #[cfg(windows)]
        {
            valid_id(claim)?;
            let (directory, name) = match self.windows_parent(path, false) {
                Ok(pair) => pair,
                Err(e) if e.code == "file_missing" => return Ok(false),
                Err(e) => return Err(e),
            };
            let claim = format!(".pipeline-apply-{claim}");
            let Some(recovery) = self.windows_open(&directory, &claim, true)? else {
                return Ok(false);
            };
            if windows::exists(&directory, name).map_err(err)? {
                return Ok(false);
            }
            windows::rename_new(&recovery, name).map_err(|_| {
                WorkbenchError::conflict(
                    "An external file prevents recovery; original remains in the recovery file",
                )
            })?;
            Ok(true)
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (path, claim);
            Ok(false)
        }
    }
    /// Whether a file set aside from `path` under `claim` is still there.
    pub(super) fn claimed(&self, path: &str, claim: &str) -> WorkbenchResult<bool> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            valid_id(claim)?;
            let (directory, _) = match self.parent(path, false) {
                Ok(pair) => pair,
                Err(e) if e.code == "file_missing" => return Ok(false),
                Err(e) => return Err(e),
            };
            let claim = std::ffi::CString::new(format!(".pipeline-apply-{claim}")).map_err(err)?;
            let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
            if unsafe {
                libc::fstatat(
                    directory.as_raw_fd(),
                    claim.as_ptr(),
                    metadata.as_mut_ptr(),
                    libc::AT_SYMLINK_NOFOLLOW,
                )
            } == 0
            {
                return Ok(true);
            }
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::NotFound {
                Ok(false)
            } else {
                Err(err(error))
            }
        }
        #[cfg(windows)]
        {
            valid_id(claim)?;
            let (directory, _) = match self.windows_parent(path, false) {
                Ok(pair) => pair,
                Err(e) if e.code == "file_missing" => return Ok(false),
                Err(e) => return Err(e),
            };
            windows::exists(&directory, &format!(".pipeline-apply-{claim}")).map_err(err)
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (path, claim);
            Ok(false)
        }
    }
    pub(super) fn clear_claim(&self, path: &str, claim: &str) -> WorkbenchResult<()> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            valid_id(claim)?;
            let (directory, _) = match self.parent(path, false) {
                Ok(pair) => pair,
                Err(e) if e.code == "file_missing" => return Ok(()),
                Err(e) => return Err(e),
            };
            let claim = std::ffi::CString::new(format!(".pipeline-apply-{claim}")).map_err(err)?;
            let result = unsafe { libc::unlinkat(directory.as_raw_fd(), claim.as_ptr(), 0) };
            if result != 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::NotFound
            {
                return Err(err(std::io::Error::last_os_error()));
            }
            crate::safety::sync_landed(&directory);
            Ok(())
        }
        #[cfg(windows)]
        {
            valid_id(claim)?;
            let (directory, _) = match self.windows_parent(path, false) {
                Ok(pair) => pair,
                Err(e) if e.code == "file_missing" => return Ok(()),
                Err(e) => return Err(e),
            };
            let claim = format!(".pipeline-apply-{claim}");
            if let Some(file) = self.windows_open(&directory, &claim, true)? {
                windows::delete(&file).map_err(err)?;
            }
            Ok(())
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (path, claim);
            Ok(())
        }
    }
}

#[test]
fn windows_device_names_are_recognized_whatever_their_case_or_extension() {
    for name in [
        "aux",
        "AUX",
        "NUL.txt",
        "con .tex",
        "Com1",
        "lpt9.log",
        "COM¹",
        "prn.tar.gz",
    ] {
        assert!(device_name(name), "{name}");
    }
    for name in [
        "auxiliary",
        "aux_files",
        "com10",
        "lpt0",
        "console.txt",
        "nul-results",
    ] {
        assert!(!device_name(name), "{name}");
    }
    // Only Windows refuses them; elsewhere they are ordinary names.
    for path in ["aux/notes.md", "NUL.txt", "paper/con.tex"] {
        assert_eq!(relative(path).is_err(), cfg!(windows), "{path}");
    }
    #[cfg(windows)]
    assert_eq!(
        relative("aux/notes.md").unwrap_err().message,
        "Windows reserves the name aux. Choose another name."
    );
}

#[cfg(unix)]
#[test]
fn atomic_save_preserves_group_write_and_mac_attributes() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let paper = temp.path().join("paper.tex");
    fs::write(&paper, b"before").unwrap();
    fs::set_permissions(&paper, fs::Permissions::from_mode(0o664)).unwrap();
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        let f = fs::File::open(&paper).unwrap();
        assert_eq!(
            unsafe {
                libc::fsetxattr(
                    f.as_raw_fd(),
                    c"user.pipeline.test".as_ptr(),
                    b"paper".as_ptr().cast(),
                    5,
                    0,
                    0,
                )
            },
            0
        );
    }
    let root = SafeRoot::open(temp.path()).unwrap();
    root.replace(
        "paper.tex",
        Some(&hash(b"before")),
        false,
        Some(b"after"),
        false,
        "save",
    )
    .unwrap();
    assert_eq!(
        fs::metadata(&paper).unwrap().permissions().mode() & 0o777,
        0o664
    );
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        let f = fs::File::open(&paper).unwrap();
        let mut attr = [0u8; 5];
        assert_eq!(
            unsafe {
                libc::fgetxattr(
                    f.as_raw_fd(),
                    c"user.pipeline.test".as_ptr(),
                    attr.as_mut_ptr().cast(),
                    5,
                    0,
                    0,
                )
            },
            5
        );
        assert_eq!(&attr, b"paper");
    }
}
