//! Whether there is room for a model right now, and whether there still is.
//!
//! A model that fits a computer on paper may not fit what is free this minute,
//! and loading it anyway can make the whole computer stall and restart. So the
//! check uses memory in use now, keeps a generous reserve for other programs,
//! and goes on while the model is loaded.

#[cfg(any(target_os = "linux", test))]
mod cgroup;

use std::time::Duration;

const GB: u64 = 1_000_000_000;

/// The memory of this computer at one moment, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub total: u64,
    /// What programs could still be given without pushing others out. Files
    /// kept in memory only to reopen them faster count as available.
    pub available: u64,
    pub swapped: u64,
    pub pressure: Pressure,
}

/// What the system itself says, where it says anything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pressure {
    #[default]
    Normal,
    Warning,
    Critical,
}

/// Memory kept for everything else: a fifth of the computer, at least 3 GB.
pub fn reserve(total: u64) -> u64 {
    (total / 5).clamp(3 * GB, 12 * GB)
}

/// Why a model can't be loaded now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It is too large for this computer, whatever is closed.
    TooLarge { needed: u64, most: u64 },
    /// It would fit if other programs used less.
    NoRoom { needed: u64, free: u64 },
    /// The computer is already short of memory.
    Pressed,
    /// The system didn't say, and a guess isn't safe.
    Unknown,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let gb = |bytes: &u64| format!("{:.1} GB", *bytes as f64 / 1e9);
        match self {
            Self::TooLarge { needed, most } => write!(
                f,
                "This model needs about {}, and this computer can safely give one {}. Choose a smaller model or a smaller Context size.",
                gb(needed),
                gb(most)
            ),
            Self::NoRoom { needed, free } => write!(
                f,
                "This model needs about {}, and {} is free now after leaving room for other apps. Close some apps, or choose a smaller model or Context size.",
                gb(needed),
                gb(free)
            ),
            Self::Pressed => write!(
                f,
                "This computer is short of memory, so Pipeline didn’t load the model. Close some apps, then try again."
            ),
            Self::Unknown => write!(
                f,
                "Pipeline couldn’t read how much memory is free, so it didn’t load the model."
            ),
        }
    }
}

impl Memory {
    /// What a model may use now, once the reserve is set aside.
    pub fn room(&self) -> u64 {
        self.available.saturating_sub(reserve(self.total))
    }

    pub fn allows(&self, needed: u64) -> Result<(), Refusal> {
        if self.total == 0 {
            return Err(Refusal::Unknown);
        }
        let most = self.total - reserve(self.total);
        if needed > most {
            return Err(Refusal::TooLarge { needed, most });
        }
        if self.pressure > Pressure::Normal {
            return Err(Refusal::Pressed);
        }
        let free = self.room();
        if needed > free {
            return Err(Refusal::NoRoom { needed, free });
        }
        Ok(())
    }
}

/// How often a loaded model's surroundings are checked.
pub const WATCH_EVERY: Duration = Duration::from_secs(2);
/// Swap written since the model was loaded that shows it doesn't fit after all.
const SWAP_GROWTH: u64 = 2 * GB;

/// Follows memory while a model is loaded.
#[derive(Debug)]
pub struct Watch {
    swapped: u64,
    low: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Fine,
    /// Give the memory back when the current work is done.
    UnloadWhenIdle,
    /// Give it back now, whatever is running.
    UnloadNow,
}

impl Watch {
    pub fn new(loaded: Memory) -> Self {
        Self {
            swapped: loaded.swapped,
            low: 0,
        }
    }

    /// One reading decides only in an emergency. Lesser trouble has to last,
    /// because a program starting can look like it for a moment.
    pub fn check(&mut self, now: Memory) -> Verdict {
        let scarce = reserve(now.total) / 4;
        let swapping = now.swapped.saturating_sub(self.swapped) > SWAP_GROWTH;
        if now.total == 0 {
            return Verdict::Fine;
        }
        if now.pressure == Pressure::Critical || (swapping && now.available < scarce * 2) {
            return Verdict::UnloadNow;
        }
        if now.pressure == Pressure::Warning || swapping || now.available < scarce {
            self.low += 1;
        } else {
            self.low = 0;
        }
        match self.low {
            0..=1 => Verdict::Fine,
            2..=14 => Verdict::UnloadWhenIdle,
            // Half a minute of it isn't passing.
            _ => Verdict::UnloadNow,
        }
    }
}

/// Reads this computer's memory. Everything is 0 where that isn't possible,
/// which [`Memory::allows`] refuses.
pub fn now() -> Memory {
    #[cfg(test)]
    if let Some(memory) = super::engine::tests::bench().memory {
        return memory;
    }
    system::now().unwrap_or_default()
}

#[cfg(target_os = "macos")]
mod system {
    use super::{Memory, Pressure};

    fn sysctl<T: Copy + Default>(name: &std::ffi::CStr) -> Option<T> {
        let mut value = T::default();
        let mut size = std::mem::size_of::<T>();
        // SAFETY: `value` is `size` bytes of plain data, and the name is a
        // terminated string that outlives the call.
        let result = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                std::ptr::from_mut(&mut value).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        (result == 0 && size == std::mem::size_of::<T>()).then_some(value)
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Swap {
        total: u64,
        available: u64,
        used: u64,
        page: u32,
        encrypted: u32,
    }

    /// The system's "free percentage" counts memory that programs are using,
    /// so this adds up what is really taken, as Activity Monitor does.
    pub fn now() -> Option<Memory> {
        let total: u64 = sysctl(c"hw.memsize")?;
        let page: u64 = sysctl::<u64>(c"hw.pagesize")?;
        // SAFETY: the struct is plain data, and `count` is its size in the
        // units the call wants.
        let pages = unsafe {
            let mut pages: libc::vm_statistics64 = std::mem::zeroed();
            let mut count = libc::HOST_VM_INFO64_COUNT;
            #[allow(deprecated)]
            let host = libc::mach_host_self();
            let result = libc::host_statistics64(
                host,
                libc::HOST_VM_INFO64,
                std::ptr::from_mut(&mut pages).cast(),
                &mut count,
            );
            (result == libc::KERN_SUCCESS).then_some(pages)?
        };
        let taken = u64::from(pages.internal_page_count)
            .saturating_sub(u64::from(pages.purgeable_count))
            + u64::from(pages.wire_count)
            + u64::from(pages.compressor_page_count);
        let pressure = match sysctl::<i32>(c"kern.memorystatus_vm_pressure_level") {
            Some(4) => Pressure::Critical,
            Some(2) => Pressure::Warning,
            _ => Pressure::Normal,
        };
        Some(Memory {
            total,
            available: total.saturating_sub(taken * page),
            swapped: sysctl::<Swap>(c"vm.swapusage").map_or(0, |swap| swap.used),
            pressure,
        })
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::{Memory, Pressure};

    pub fn now() -> Option<Memory> {
        let all = std::fs::read_to_string("/proc/meminfo").ok()?;
        let pressure = std::fs::read_to_string("/proc/pressure/memory").unwrap_or_default();
        let whole = super::from_proc(&all, &pressure).unwrap_or(Memory {
            pressure: Pressure::Normal,
            ..Default::default()
        });
        Some(match super::cgroup::limit() {
            Some(limit) => limit.within(whole),
            None => whole,
        })
    }
}

/// Linux's own reckoning of what can still be given out, and the share of time
/// every program spent waiting for memory.
#[cfg(any(target_os = "linux", test))]
fn from_proc(all: &str, pressure: &str) -> Option<Memory> {
    let field = |name: &str| {
        let line = all.lines().find(|line| line.starts_with(name))?;
        let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb * 1024)
    };
    let swap = field("SwapTotal:").zip(field("SwapFree:"));
    Some(Memory {
        total: field("MemTotal:")?,
        available: field("MemAvailable:")?,
        swapped: swap.map_or(0, |(total, free)| total.saturating_sub(free)),
        pressure: stalled(pressure),
    })
}

/// What Linux's record of time spent waiting for memory comes to.
#[cfg(any(target_os = "linux", test))]
fn stalled(record: &str) -> Pressure {
    let share = record
        .lines()
        .find_map(|line| line.strip_prefix("full avg10="))
        .and_then(|rest| rest.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0);
    match share {
        20.0.. => Pressure::Critical,
        5.0.. => Pressure::Warning,
        _ => Pressure::Normal,
    }
}

#[cfg(windows)]
mod system {
    use super::{Memory, Pressure};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    pub fn now() -> Option<Memory> {
        // SAFETY: the struct is plain data with its length set, as asked.
        let status = unsafe {
            let mut status: MEMORYSTATUSEX = std::mem::zeroed();
            status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            (GlobalMemoryStatusEx(&mut status) != 0).then_some(status)?
        };
        let committed = status
            .ullTotalPageFile
            .saturating_sub(status.ullAvailPageFile);
        Some(Memory {
            total: status.ullTotalPhys,
            available: status.ullAvailPhys,
            swapped: committed.saturating_sub(status.ullTotalPhys),
            pressure: match status.dwMemoryLoad {
                96.. => Pressure::Critical,
                91.. => Pressure::Warning,
                _ => Pressure::Normal,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac(available: u64) -> Memory {
        Memory {
            total: 48 * GB,
            available: available * GB,
            ..Default::default()
        }
    }

    #[test]
    fn a_model_needs_room_now_and_not_only_on_paper() {
        // The crash: 17 GB fits 48 GB on paper, with other work taking the rest.
        let busy = mac(20).allows(17 * GB);
        assert!(matches!(busy, Err(Refusal::NoRoom { .. })), "{busy:?}");
        assert_eq!(mac(30).allows(17 * GB), Ok(()));
        let large = mac(47).allows(45 * GB).unwrap_err();
        assert!(matches!(large, Refusal::TooLarge { .. }));
        assert!(large.to_string().contains("Choose a smaller model"));
        let pressed = Memory {
            pressure: Pressure::Warning,
            ..mac(40)
        };
        assert_eq!(pressed.allows(GB), Err(Refusal::Pressed));
        assert_eq!(Memory::default().allows(GB), Err(Refusal::Unknown));
    }

    #[test]
    fn the_reserve_grows_with_the_computer() {
        assert_eq!(reserve(8 * GB), 3 * GB);
        assert_eq!(reserve(32 * GB), 6_400_000_000);
        assert_eq!(reserve(128 * GB), 12 * GB);
    }

    #[test]
    fn a_loaded_model_gives_way_before_the_computer_stalls() {
        let mut watch = Watch::new(mac(20));
        assert_eq!(watch.check(mac(12)), Verdict::Fine);
        // Low for a moment, then for a while, then for too long.
        assert_eq!(watch.check(mac(1)), Verdict::Fine);
        assert_eq!(watch.check(mac(1)), Verdict::UnloadWhenIdle);
        assert_eq!(watch.check(mac(12)), Verdict::Fine);
        let verdicts: Vec<_> = (0..16).map(|_| watch.check(mac(1))).collect();
        assert_eq!(verdicts.last(), Some(&Verdict::UnloadNow));
        // Swapping with little left, and the system's own alarm, don't wait.
        let swapping = Memory {
            swapped: 3 * GB,
            ..mac(3)
        };
        assert_eq!(Watch::new(mac(20)).check(swapping), Verdict::UnloadNow);
        let alarm = Memory {
            pressure: Pressure::Critical,
            ..mac(20)
        };
        assert_eq!(Watch::new(mac(20)).check(alarm), Verdict::UnloadNow);
    }

    #[test]
    fn linux_memory_is_read_from_its_own_files() {
        let all = "MemTotal:       16000000 kB\nMemFree: 1000 kB\nMemAvailable:    8000000 kB\nSwapTotal: 2000 kB\nSwapFree: 500 kB\n";
        let read = from_proc(all, "some avg10=9.0 avg60=0\nfull avg10=6.50 avg60=0.1\n").unwrap();
        assert_eq!(read.available, 8_000_000 * 1024);
        assert_eq!(read.swapped, 1500 * 1024);
        assert_eq!(read.pressure, Pressure::Warning);
        assert_eq!(from_proc("", ""), None);
    }

    #[test]
    fn this_computer_says_how_much_memory_it_has() {
        let read = system::now().unwrap();
        assert!(read.total > GB, "{read:?}");
        assert!(
            read.available > 0 && read.available < read.total,
            "{read:?}"
        );
    }
}
