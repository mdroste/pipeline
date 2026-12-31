//! A memory limit Linux holds Pipeline to, such as a container's or one set on
//! the session it was started in.
//!
//! Linux describes the whole computer's memory even where a limit applies, and
//! ends a program that passes it. The engine runs in Pipeline's own group, so a
//! limit on that group, or on any group around it, is the most a model can have.

use super::{stalled, Memory, Pressure};
use std::path::{Component, Path};

/// What the groups around Pipeline leave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Limit {
    /// The smallest limit on any of them.
    most: u64,
    /// The least room left under any of them, which other programs in a larger
    /// group may be using.
    left: u64,
    pressure: Pressure,
}

impl Limit {
    pub(super) fn within(self, computer: Memory) -> Memory {
        Memory {
            total: computer.total.min(self.most),
            available: computer.available.min(self.left),
            pressure: computer.pressure.max(self.pressure),
            ..computer
        }
    }
}

#[cfg(target_os = "linux")]
pub(super) fn limit() -> Option<Limit> {
    let own = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    around(&own, Path::new("/sys/fs/cgroup"))
}

/// Looks at Pipeline's group and each one around it. `own` is the system's
/// record of the group, and `root` the folder that has them all. A group
/// without a limit says `max`, and one that can't be read says nothing.
fn around(own: &str, root: &Path) -> Option<Limit> {
    let path = own.lines().find_map(|line| line.strip_prefix("0::"))?;
    let steps = Path::new(path).components();
    // Never above the root, where a container sees only its own groups.
    let own = steps.fold(root.to_path_buf(), |group, step| match step {
        Component::Normal(name) => group.join(name),
        _ => group,
    });
    own.ancestors()
        .take_while(|group| group.starts_with(root))
        .filter_map(on)
        .reduce(|one, other| Limit {
            most: one.most.min(other.most),
            left: one.left.min(other.left),
            pressure: one.pressure.max(other.pressure),
        })
}

/// The limit on one group. Past `memory.high` the system slows its programs
/// down until they give memory back, and past `memory.max` it ends one.
fn on(group: &Path) -> Option<Limit> {
    let read = |name: &str| std::fs::read_to_string(group.join(name)).ok();
    let number = |name: &str| read(name)?.trim().parse::<u64>().ok();
    let limits = [number("memory.max"), number("memory.high")];
    let most = limits.into_iter().flatten().min()?;
    // Files kept in memory only to reopen them faster count against the group,
    // but the system drops them before it runs out.
    let kept: u64 = read("memory.stat").map_or(0, |all| {
        all.lines()
            .filter_map(|line| line.split_once(' '))
            .filter(|(name, _)| ["active_file", "inactive_file"].contains(name))
            .filter_map(|(_, bytes)| bytes.trim().parse::<u64>().ok())
            .sum()
    });
    let used = number("memory.current").unwrap_or(0).saturating_sub(kept);
    Some(Limit {
        most,
        left: most.saturating_sub(used),
        pressure: read("memory.pressure").map_or(Pressure::Normal, |record| stalled(&record)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn group(root: &Path, path: &str, files: &[(&str, String)]) {
        let folder = root.join(path);
        std::fs::create_dir_all(&folder).unwrap();
        for (name, text) in files {
            std::fs::write(folder.join(name), format!("{text}\n")).unwrap();
        }
    }

    fn bytes(gb: u64) -> String {
        (gb * GB).to_string()
    }

    fn computer() -> Memory {
        Memory {
            total: 64 * GB,
            available: 50 * GB,
            swapped: GB,
            pressure: Pressure::Normal,
        }
    }

    #[test]
    fn a_limit_on_any_group_around_pipeline_holds() {
        let root = tempfile::tempdir().unwrap();
        let max = || "max".to_owned();
        group(
            root.path(),
            "user.slice",
            &[
                ("memory.max", bytes(16)),
                ("memory.high", bytes(12)),
                ("memory.current", bytes(9)),
                (
                    "memory.stat",
                    format!(
                        "anon 5\nactive_file {}\ninactive_file {}",
                        bytes(1),
                        bytes(2)
                    ),
                ),
                (
                    "memory.pressure",
                    "some avg10=9.00 avg60=0.00\nfull avg10=6.00 avg60=0.00".into(),
                ),
            ],
        );
        group(
            root.path(),
            "user.slice/app.scope",
            &[("memory.max", max()), ("memory.high", max())],
        );
        let own = "0::/user.slice/app.scope\n";
        let limit = around(own, root.path()).unwrap();
        // 9 GB is counted, and 3 GB of it is files the system can drop.
        assert_eq!(
            limit,
            Limit {
                most: 12 * GB,
                left: 6 * GB,
                pressure: Pressure::Warning
            }
        );
        let seen = limit.within(computer());
        assert_eq!((seen.total, seen.available), (12 * GB, 6 * GB));
        assert_eq!((seen.swapped, seen.pressure), (GB, Pressure::Warning));
        // A model sized for the whole computer is no longer admitted.
        assert_eq!(computer().allows(20 * GB), Ok(()));
        assert!(seen.allows(20 * GB).is_err());
        // Pipeline's own smaller limit counts, and so does the room that is
        // left in the group around it.
        group(
            root.path(),
            "user.slice/app.scope",
            &[("memory.max", bytes(8)), ("memory.current", bytes(1))],
        );
        let limit = around(own, root.path()).unwrap();
        assert_eq!((limit.most, limit.left), (8 * GB, 6 * GB));
    }

    #[test]
    fn a_container_sees_its_limit_at_the_root() {
        let root = tempfile::tempdir().unwrap();
        group(
            root.path(),
            "",
            &[("memory.max", bytes(4)), ("memory.current", bytes(1))],
        );
        for own in ["0::/\n", "0::/../../elsewhere\n"] {
            let limit = around(own, root.path()).unwrap();
            assert_eq!((limit.most, limit.left), (4 * GB, 3 * GB), "{own}");
        }
    }

    #[test]
    fn no_limit_changes_nothing() {
        let root = tempfile::tempdir().unwrap();
        group(root.path(), "app.scope", &[("memory.max", "max".into())]);
        assert_eq!(around("0::/app.scope\n", root.path()), None);
        assert_eq!(around("0::/gone\n", root.path()), None);
        // Only the older kind of group, which names each resource.
        assert_eq!(around("4:memory:/app.scope\n", root.path()), None);
        assert_eq!(around("", root.path()), None);
        // A limit above what the computer has.
        let wide = Limit {
            most: 90 * GB,
            left: 80 * GB,
            pressure: Pressure::Normal,
        };
        assert_eq!(wide.within(computer()), computer());
    }
}
