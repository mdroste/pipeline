#!/usr/bin/env python3
"""Take turns building and testing, so parallel work doesn't overload the computer.

    scripts/dev/turn.py cargo check --lib --tests
    scripts/dev/turn.py cargo test --locked --lib workbench::project
    scripts/dev/turn.py npx vitest run src/lib/motion.test.ts
    scripts/dev/turn.py --as test ./my-script.sh
    scripts/dev/turn.py quiet 15 "Stata timings" -- stata-mp -b do time.do
    scripts/dev/turn.py status

Every checkout and worktree on the computer shares one queue. Two builds may run
at once, and beside them one full test suite or two filtered runs. `cargo test`
compiles in a build place and gives that up before its tests start. `quiet`
waits for everything running, then keeps the queue empty for its command.

A job is one file in the queue folder, locked for as long as the job lives. The
system drops the lock when the job ends for any reason, so a crash can't leave a
place taken. The job's own children share the lock: if only this script is
killed, the place stays taken until the build it started is gone too.

Needs Python 3.9 on macOS or Linux.
"""
from __future__ import annotations

import fcntl
import json
import os
import shutil
import signal
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path

PLACES = {"build": 2, "test": 2}
NEEDS = {
    "build": {"build": 1},
    "test": {"test": 1},
    "full": {"test": 2},
    "quiet": dict(PLACES),
}
NAMES = {"build": "a build place", "test": "a test place", "full": "both test places", "quiet": "a quiet computer"}
QUIET_LIMIT_MINUTES = 15
LOW_MEMORY_PERCENT = 10
LOW_MEMORY_PATIENCE_SECONDS = 300
POLL_SECONDS = 0.5
REPORT_SECONDS = 120
STOP_SECONDS = 10
# Only the ones that make nothing that runs. See parallel-rustc.sh.
CHECKS = {"check", "clippy"}
# Set for everything a job starts, so a command that calls this script again
# runs at once instead of waiting for its own place.
HELD = "PIPELINE_TURN_HELD"


class UsageError(Exception):
    pass


def queue_folder() -> Path:
    chosen = os.environ.get("PIPELINE_TURNS_DIR")
    if chosen:
        return Path(chosen)
    if sys.platform == "darwin":
        return Path.home() / "Library/Caches/pipeline-turns"
    return Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "pipeline-turns"


# What a command needs


def _positionals(arguments, with_value):
    """Arguments that are neither options nor the values of options."""
    found, skip = [], False
    for argument in arguments:
        if skip:
            skip = False
        elif argument.startswith("-"):
            skip = argument in with_value
        else:
            found.append(argument)
    return found


CARGO_VALUES = {
    "--bench", "--bin", "--color", "--config", "--example", "--exclude", "--features", "--jobs",
    "--manifest-path", "--message-format", "--package", "--profile", "--target", "--target-dir",
    "--test", "-C", "-F", "-Z", "-j", "-p",
}
RUST_TEST_VALUES = {"--color", "--format", "--logfile", "--shuffle-seed", "--skip", "--test-threads", "-Z"}
VITEST_VALUES = {
    "--config", "--environment", "--exclude", "--maxWorkers", "--outputFile", "--pool", "--project",
    "--reporter", "--root", "--testNamePattern", "--testTimeout", "-c", "-r", "-t",
}


def cargo_phases(command):
    rest = command[1:]
    toolchain = [rest.pop(0)] if rest and rest[0].startswith("+") else []
    words = _positionals(rest, CARGO_VALUES)
    action = words[0] if words else ""
    if action in {"build", "b", "check", "c", "clippy", "doc", "rustc"}:
        return [("build", command)]
    if action not in {"test", "t"}:
        return None
    split = rest.index("--") if "--" in rest else len(rest)
    before, after = rest[:split], rest[split:]
    if "--no-run" in before:
        return [("build", command)]
    filtered = len(_positionals(before, CARGO_VALUES)) > 1 or _positionals(after[1:], RUST_TEST_VALUES)
    chosen = {argument.split("=")[0] for argument in before}
    small_targets = chosen & {"--bin", "--bins", "--example", "--examples", "--test", "--bench", "--benches"}
    whole_library = chosen & {"--lib", "--tests", "--all-targets"}
    kind = "test" if filtered or (small_targets and not whole_library) else "full"
    compile_only = [command[0], *toolchain, *before, "--no-run", *after]
    return [("build", compile_only), (kind, command)]


def node_phases(command):
    program, rest = Path(command[0]).name, command[1:]
    if program == "npm":
        words = [word for word in rest if not word.startswith("-")]
        if words[:1] in (["test"], ["t"]):
            files = words[1:]
        elif words[:2] == ["run", "test"]:
            files = words[2:]
        elif words[:2] == ["run", "test:rust"]:
            compile_only = [*command, *([] if "--" in command else ["--"]), "--no-run"]
            if "--no-run" in rest:
                return [("build", command)]
            return [("build", compile_only), ("test" if words[2:] else "full", command)]
        elif words[:2] == ["run", "build"] or words[:3] == ["run", "tauri", "build"]:
            return [("build", command)]
        else:
            return None
        return [("test" if files else "full", command)]
    words = _positionals(rest, VITEST_VALUES)
    if program == "npx":
        program, words = (words[0], words[1:]) if words else ("", [])
    if program == "vitest":
        files = words[1:] if words[:1] == ["run"] else words
        return [("test" if files else "full", command)]
    if program == "tsc" or (program in {"vite", "tauri"} and words[:1] == ["build"]):
        return [("build", command)]
    return None


def phases(command, chosen=None):
    """The steps of a command, each with the kind of place it needs."""
    if chosen:
        return [(chosen, command)]
    program = Path(command[0]).name
    found = cargo_phases(command) if program == "cargo" else node_phases(command)
    if found is None:
        raise UsageError(f"Say what this needs: --as build, --as test or --as full, before `{' '.join(command)}`.")
    return found


def build_folder(kind: str, command):
    """Where Cargo builds. It locks this folder while it compiles, and before it
    starts tests, so a job there can only wait for a build in progress."""
    if kind == "quiet" or Path(command[0]).name != "cargo":
        return None
    chosen = os.environ.get("CARGO_TARGET_DIR")
    here = Path.cwd()
    root = next((folder for folder in (here, *here.parents) if (folder / "Cargo.toml").exists()), here)
    return os.path.realpath(chosen or root / "target")


# The queue


@contextmanager
def queue_mutex(folder: Path):
    with open(folder / "mutex.lock", "w") as mutex:
        fcntl.flock(mutex, fcntl.LOCK_EX)
        yield


def live_jobs(folder: Path):
    """Jobs in the order they arrived. Call with the mutex held."""
    jobs = []
    for path in sorted((folder / "jobs").glob("[0-9]*")):
        with open(path) as file:
            try:
                fcntl.flock(file, fcntl.LOCK_SH | fcntl.LOCK_NB)
            except OSError:
                jobs.append({**json.load(file), "path": path})
            else:
                path.unlink()
    return jobs


class Job:
    def __init__(self, folder: Path, kind: str, label: str, builds_in=None):
        self.folder, self.kind, self.needs = folder, kind, NEEDS[kind]
        self.record = {
            "pid": os.getpid(), "kind": kind, "label": label, "folder": os.getcwd(),
            "since": time.time(), "running": False, "builds_in": builds_in,
        }
        (folder / "jobs").mkdir(parents=True, exist_ok=True)
        # Locked under a name nobody reads yet, so it is never seen unlocked.
        draft = folder / "jobs" / f".{os.getpid()}-{time.time_ns()}"
        self.file = open(draft, "w")
        fcntl.flock(self.file, fcntl.LOCK_EX)
        self._write()
        with queue_mutex(folder):
            self.path = folder / "jobs" / f"{time.time_ns():020d}-{os.getpid()}"
            draft.rename(self.path)

    def _write(self):
        self.file.seek(0)
        self.file.truncate()
        json.dump(self.record, self.file)
        self.file.flush()

    def try_start(self):
        """Take the place, or return the jobs that stand in the way."""
        with queue_mutex(self.folder):
            jobs = live_jobs(self.folder)
            running = [job for job in jobs if job["running"]]
            earlier = [job for job in jobs if not job["running"] and job["path"].name < self.path.name]
            mine = self.record["builds_in"]
            building = [job for job in running if job["kind"] == "build"]
            rivals = building + [job for job in earlier if self.kind == job["kind"] == "build"]
            same_folder = [job for job in rivals if mine and job["builds_in"] == mine]
            if same_folder:
                return same_folder
            # A job held up only by its build folder lets the others pass.
            busy = {job["builds_in"] for job in building} - {None}
            earlier = [
                job for job in earlier
                if job["builds_in"] not in busy and self.needs.keys() & NEEDS[job["kind"]].keys()
            ]
            used = {place: sum(NEEDS[job["kind"]].get(place, 0) for job in running) for place in PLACES}
            if earlier or any(used[place] + count > PLACES[place] for place, count in self.needs.items()):
                blocking = [job for job in running if self.needs.keys() & NEEDS[job["kind"]].keys()]
                return blocking + earlier
            self.record.update(running=True, since=time.time())
            self._write()
            return []

    def wait(self):
        started = reported = time.monotonic()
        low_since = None
        first = True
        while True:
            if memory_is_low() and (low_since is None or time.monotonic() - low_since < LOW_MEMORY_PATIENCE_SECONDS):
                low_since = low_since or time.monotonic()
                reason = "Memory is nearly full."
            else:
                ahead = self.try_start()
                if not ahead:
                    break
                reason = "Ahead: " + "; ".join(describe(job) for job in ahead)
            if first or time.monotonic() - reported >= REPORT_SECONDS:
                say(f"waiting for {NAMES[self.kind]}. {reason}")
                first, reported = False, time.monotonic()
            time.sleep(POLL_SECONDS)
        waited = time.monotonic() - started
        if waited >= 1:
            say(f"started after waiting {duration(waited)}.")

    def finish(self):
        if self.file.closed:
            return
        with queue_mutex(self.folder):
            self.path.unlink(missing_ok=True)
        # Unlocking frees the place even if something the job left running
        # still has a copy of the file open.
        fcntl.flock(self.file, fcntl.LOCK_UN)
        self.file.close()


def memory_is_low() -> bool:
    try:
        if sys.platform == "darwin":
            free = int(subprocess.check_output(["/usr/sbin/sysctl", "-n", "kern.memorystatus_level"]))
        else:
            sizes = dict(line.split(":") for line in Path("/proc/meminfo").read_text().splitlines())
            free = 100 * int(sizes["MemAvailable"].split()[0]) // int(sizes["MemTotal"].split()[0])
    except (OSError, ValueError, KeyError, subprocess.SubprocessError):
        return False
    return free < LOW_MEMORY_PERCENT


# Running a command


def without_apple_python(env: dict) -> dict:
    """The environment without what Apple's python3 adds to everything it starts.

    This script runs under whichever Python a session finds first. With these
    variables in only some builds, Cargo compiles the C libraries, and all that
    use them, again each time the two kinds alternate. Someone's own values stay:
    the four are dropped only when they are together and as Apple sets them.
    """
    sdk = env.get("SDKROOT", "")
    added = {"CPATH": "/usr/local/include", "LIBRARY_PATH": "/usr/local/lib"}
    if sdk.endswith(".sdk") and env.get("MANPATH", "").startswith(f"{sdk}/") and added.items() <= env.items():
        return {name: value for name, value in env.items() if name not in {*added, "SDKROOT", "MANPATH"}}
    return env


def environment(kind: str, folder: Path, command=()) -> dict:
    env = {**without_apple_python(dict(os.environ)), HELD: "1"}
    if list(command[:1]) == ["cargo"] and CHECKS & set(command[1:3]):
        if not env.get("PIPELINE_SERIAL_CHECKS"):
            env.setdefault("RUSTC_WRAPPER", str(Path(__file__).with_name("parallel-rustc.sh")))
    if kind == "quiet":
        return env
    cores = os.cpu_count() or 4
    env["CARGO_BUILD_JOBS"] = str(max(2, cores // 3))
    if kind == "build":
        return env
    threads = str(max(2, cores * 2 // 3 if kind == "full" else cores // 3))
    env["RUST_TEST_THREADS"] = env["VITEST_MAX_WORKERS"] = threads
    git = direct_git(folder)
    if git:
        env["PATH"] = f"{git}{os.pathsep}{env.get('PATH', '')}"
    return env


def direct_git(folder: Path):
    """A folder with the Git behind Apple's launcher, which is slow to start."""
    if sys.platform != "darwin" or shutil.which("git") != "/usr/bin/git":
        return None
    try:
        real = Path(first_line("/usr/bin/xcrun", "-f", "git"))
        # Git looks for its helper programs and templates beside the folder it
        # was started from, so those are linked too. Xcode's own folder can't go
        # on the path, because its Python and compilers would come with it.
        copy = folder / "apple-git"
        link(copy / "bin" / "git", real)
        for name in ("libexec", "share"):
            link(copy / name, real.parent.parent / name)
        # Without its helpers Git still starts, but submodules and hooks fail.
        if Path(first_line(str(copy / "bin" / "git"), "--exec-path"), "git-submodule").exists():
            return copy / "bin"
    except (OSError, subprocess.SubprocessError):
        pass
    return None


def first_line(*command) -> str:
    return subprocess.check_output(command, text=True, stderr=subprocess.DEVNULL, timeout=30).strip()


def link(path: Path, target: Path):
    if path.is_symlink() and os.readlink(path) == str(target):
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    draft = path.with_name(f".{path.name}-{os.getpid()}")
    draft.symlink_to(target)
    draft.replace(path)


class Child:
    """The running command. Signals sent to this script stop all of it."""

    def __init__(self):
        self.process = None
        # In a terminal the command stays in the foreground group, where
        # Control-C already reaches it.
        self.own_group = not sys.stdin.isatty()

    def _prepare(self, kind):
        # Tests have time limits, so they yield less than builds do.
        os.nice({"build": 10, "quiet": 0}.get(kind, 5))
        if self.own_group:
            os.setpgid(0, 0)
        # A shell starts background jobs with this ignored, and so would the
        # tests that check whether Pipeline can interrupt a program.
        signal.signal(signal.SIGINT, signal.SIG_DFL)

    def start(self, command, env, job):
        self.process = subprocess.Popen(
            command, env=env, preexec_fn=lambda: self._prepare(job.kind), pass_fds=(job.file.fileno(),)
        )

    def stop(self, number):
        if self.process is None or self.process.poll() is not None:
            return
        try:
            if self.own_group:
                os.killpg(self.process.pid, number)
            else:
                self.process.send_signal(number)
        except ProcessLookupError:
            pass

    def end(self):
        """After a signal, wait until the command is gone, then insist."""
        if self.process is None:
            return
        try:
            self.process.wait(timeout=STOP_SECONDS)
        except subprocess.TimeoutExpired:
            self.stop(signal.SIGKILL)
            self.process.wait()


class Stopped(Exception):
    pass


def run_phase(folder: Path, kind: str, command, label: str, child: Child, limit=None, before_release=None) -> int:
    job = Job(folder, kind, label, build_folder(kind, command))
    try:
        job.wait()
        if command is None:
            time.sleep(limit)
            return 0
        child.start(command, environment(kind, folder, command), job)
        try:
            return exit_code(child.process.wait(timeout=limit))
        except subprocess.TimeoutExpired:
            job.finish()
            say(before_release)
            return exit_code(child.process.wait())
    except Stopped:
        child.end()
        raise
    finally:
        job.finish()


def exit_code(status: int) -> int:
    return 128 - status if status < 0 else status


# The command line


def say(message: str):
    print(f"turn: {message}", file=sys.stderr, flush=True)


def duration(seconds: float) -> str:
    return f"{seconds:.0f} s" if seconds < 90 else f"{seconds / 60:.0f} min"


def describe(job) -> str:
    state = "running" if job["running"] else "waiting"
    return f"{job['label']} in {job['folder']} ({state} {duration(time.time() - job['since'])}, process {job['pid']})"


def show_status(folder: Path) -> int:
    (folder / "jobs").mkdir(parents=True, exist_ok=True)
    with queue_mutex(folder):
        jobs = live_jobs(folder)
    for job in jobs:
        print(f"{job['kind']:6} {describe(job)}")
    if not jobs:
        print("Nothing is running or waiting.")
    return 0


def quiet(folder: Path, arguments, child: Child) -> int:
    command = None
    if "--" in arguments:
        split = arguments.index("--")
        arguments, command = arguments[:split], arguments[split + 1:]
    try:
        minutes = float(arguments[0])
        reason = " ".join(arguments[1:])
    except (IndexError, ValueError):
        minutes, reason = 0, ""
    if not 0 < minutes <= QUIET_LIMIT_MINUTES or not reason or command == []:
        raise UsageError(f'Write: quiet <minutes, up to {QUIET_LIMIT_MINUTES}> "<reason>" [-- <command>]')
    over = f"the {arguments[0]} quiet minutes are over, so other work may start. Your command is still running."
    return run_phase(folder, "quiet", command, f"quiet: {reason}", child, minutes * 60, over)


def main(arguments) -> int:
    if not arguments or arguments[0] in {"-h", "--help"}:
        print(__doc__.strip())
        return 0 if arguments else 2
    folder = queue_folder()
    if arguments == ["status"]:
        return show_status(folder)

    child = Child()

    def stop(number, _frame):
        child.stop(number)
        raise Stopped(number)

    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, stop)
    try:
        if arguments[0] == "quiet":
            if os.environ.get(HELD):
                raise UsageError("quiet can't start inside another turn.")
            return quiet(folder, arguments[1:], child)
        chosen = None
        if arguments[0] == "--as":
            chosen, arguments = (arguments[1:2] or [""])[0], arguments[2:]
            if chosen not in {"build", "test", "full"} or not arguments:
                raise UsageError("Write: --as build|test|full <command>")
        steps = phases(arguments, chosen)
        if os.environ.get(HELD):
            os.execvp(arguments[0], arguments)
        for kind, command in steps:
            code = run_phase(folder, kind, command, " ".join(command)[:100], child)
            if code:
                break
        return code
    except Stopped as stopped:
        return 128 + stopped.args[0]
    except FileNotFoundError as missing:
        say(f"can't start: {missing}")
        return 127
    except UsageError as error:
        say(str(error))
        return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
