//! Dependency-free compatibility command. The signed desktop executable owns
//! the engine, resources and version. Keep this file usable by plain rustc.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MARKER: &str = "pipeline-cli-launcher-v1";
const LOCATOR: &str = "pipeline-cli-app";

#[cfg(windows)]
fn own_process_tree() -> std::io::Result<()> {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct BasicLimits {
        process_time: i64,
        job_time: i64,
        flags: u32,
        minimum_working_set: usize,
        maximum_working_set: usize,
        active_process_limit: u32,
        affinity: usize,
        priority: u32,
        scheduling: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct ExtendedLimits {
        basic: BasicLimits,
        io_counters: [u64; 6],
        process_memory: usize,
        job_memory: usize,
        peak_process_memory: usize,
        peak_job_memory: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(
            job: *mut c_void,
            class: i32,
            info: *const c_void,
            size: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    // Assign the launcher before spawning: Windows then assigns every child
    // atomically, before its first instruction. The job handle is NOT inheritable.
    // Keep it open until process exit, including abrupt termination. Closing it
    // sooner would terminate this process as well as the engine and descendants.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let mut limits = ExtendedLimits::default();
        limits.basic.flags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if SetInformationJobObject(
            job,
            9,
            (&limits as *const ExtendedLimits).cast(),
            std::mem::size_of::<ExtendedLimits>() as u32,
        ) == 0
            || AssignProcessToJobObject(job, GetCurrentProcess()) == 0
        {
            let error = std::io::Error::last_os_error();
            CloseHandle(job);
            return Err(error);
        }
    }
    Ok(())
}

fn application(executable: &Path) -> Result<PathBuf, String> {
    let directory = executable.parent().ok_or("Missing command directory")?;
    // Bundled commands and symlinks to them preserve their original location.
    let sibling = directory.join(if cfg!(windows) {
        "pipeline-gui.exe"
    } else {
        "pipeline-gui"
    });
    if sibling.is_file() {
        return Ok(sibling);
    }
    let locator = directory.join(LOCATOR);
    let metadata = std::fs::symlink_metadata(&locator).map_err(|_| "Pipeline was moved or removed. Open Settings → Advanced & About → Command-line tools and choose Repair.")?;
    if !metadata.is_file() || metadata.len() > 32_768 {
        return Err(
            "Invalid Pipeline command location; repair Command-line tools in Settings.".into(),
        );
    }
    let contents = std::fs::read_to_string(locator).map_err(|e| e.to_string())?;
    let app = PathBuf::from(contents);
    if !app.is_absolute() || !app.is_file() {
        return Err("Pipeline was moved or removed. Repair Command-line tools in Settings.".into());
    }
    Ok(app)
}

pub fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // Used by packaging and the app before installing a launcher. Does not
    // start the GUI or depend on its location.
    if args.as_slice() == [std::ffi::OsString::from("--pipeline-launcher-info")] {
        println!("{MARKER}");
        return;
    }
    let result = std::env::current_exe()
        .map_err(|e| e.to_string())
        .and_then(|path| application(&path));
    let app = match result {
        Ok(app) => app,
        Err(error) => {
            eprintln!("pipeline-cli: {error}");
            std::process::exit(1);
        }
    };
    let mut command = Command::new(app);
    command
        .arg("--pipeline-cli")
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = command.exec();
        eprintln!("pipeline-cli: {error}");
        std::process::exit(1);
    }
    #[cfg(windows)]
    {
        if let Err(error) = own_process_tree() {
            eprintln!("pipeline-cli: could not own the engine process tree: {error}");
            std::process::exit(1);
        }
        // Ctrl+C belongs to the engine. Do not let the waiting launcher exit
        // early or set the inheritable CTRL_C_EVENT-ignore process flag.
        unsafe extern "system" fn control(event: u32) -> i32 {
            i32::from(event <= 1)
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetConsoleCtrlHandler(
                handler: Option<unsafe extern "system" fn(u32) -> i32>,
                add: i32,
            ) -> i32;
        }
        unsafe {
            SetConsoleCtrlHandler(Some(control), 1);
        }
        match command.status() {
            Ok(status) => std::process::exit(status.code().unwrap_or(1)),
            Err(error) => {
                eprintln!("pipeline-cli: {error}");
                std::process::exit(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_app_is_an_actionable_error() {
        let error = application(Path::new("/missing/pipeline-cli")).unwrap_err();
        assert!(error.contains("Repair"));
    }
}
