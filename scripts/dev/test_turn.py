"""Tests for turn.py. Run with: npm run test:turn, from gui/."""
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))
import turn  # noqa: E402

SCRIPT = str(Path(__file__).with_name("turn.py"))
# Notes when it starts and ends, so tests can see what overlapped.
WORK = "import sys,time\nlog=open(sys.argv[1],'a',buffering=1)\nlog.write(f'start {sys.argv[2]} {time.time()}\\n')\ntime.sleep(float(sys.argv[3]))\nlog.write(f'end {sys.argv[2]} {time.time()}\\n')"


def until(check, seconds=20):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        found = check()
        if found:
            return found
        time.sleep(0.05)
    raise AssertionError("timed out")


class Queue(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        self.log = self.root / "log"
        self.log.touch()
        self.env = {**os.environ, "PIPELINE_TURNS_DIR": str(self.root / "queue")}
        self.env.pop(turn.HELD, None)
        self.started = []
        self.addCleanup(self.stop_all)

    def stop_all(self):
        for process in self.started:
            if process.poll() is None:
                process.terminate()
            process.communicate()

    def turn(self, *arguments, **options):
        process = subprocess.Popen(
            [sys.executable, SCRIPT, *arguments], env={**self.env, **options.pop("env", {})}, stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, **options,
        )
        self.started.append(process)
        return process

    def work(self, kind, name, seconds):
        return self.turn("--as", kind, *self.command(name, seconds))

    def command(self, name, seconds):
        return [sys.executable, "-c", WORK, str(self.log), name, str(seconds)]

    def events(self):
        return [line.split() for line in self.log.read_text().splitlines()]

    def began(self, name):
        return any(event[:2] == ["start", name] for event in self.events())

    def ended(self, name):
        return any(event[:2] == ["end", name] for event in self.events())

    def jobs(self):
        folder = self.root / "queue"
        with turn.queue_mutex(folder):
            return turn.live_jobs(folder)

    def waiting(self, count):
        return until(lambda: sum(not job["running"] for job in self.jobs()) == count)

    def most_at_once(self):
        now = most = 0
        for event in sorted(self.events(), key=lambda event: float(event[2])):
            now += 1 if event[0] == "start" else -1
            most = max(most, now)
        return most

    def test_only_two_builds_run_at_once(self):
        for process in [self.work("build", f"b{n}", 0.6) for n in range(5)]:
            self.assertEqual(process.wait(30), 0)
        self.assertEqual(len(self.events()), 10)
        self.assertEqual(self.most_at_once(), 2)

    def test_full_suites_run_alone_and_in_the_order_they_came(self):
        names = ["one", "two", "three", "four"]
        processes = []
        for count, name in enumerate(names):
            processes.append(self.work("full", name, 0.5 if count else 3))
            until(lambda: self.began("one"))
            self.waiting(count)
        for process in processes:
            self.assertEqual(process.wait(30), 0)
        self.assertEqual([event[1] for event in self.events() if event[0] == "start"], names)
        self.assertEqual(self.most_at_once(), 1)

    def test_a_small_run_does_not_pass_a_full_suite_that_came_first(self):
        self.work("test", "small", 2)
        until(lambda: self.began("small"))
        full = self.work("full", "full", 0.2)
        self.waiting(1)
        late = self.work("test", "late", 0.2)
        self.waiting(2)
        # Builds use other places, so they go ahead meanwhile.
        self.assertEqual(self.work("build", "build", 0).wait(20), 0)
        self.assertFalse(self.ended("small"))
        self.assertEqual((full.wait(20), late.wait(20)), (0, 0))
        order = [event[1] for event in self.events() if event[0] == "start"]
        self.assertLess(order.index("full"), order.index("late"))

    def test_a_killed_job_keeps_its_place_until_its_command_is_gone(self):
        first = self.work("full", "first", 2.5)
        until(lambda: self.began("first"))
        first.kill()
        first.wait(10)
        self.assertEqual(self.work("full", "second", 0).wait(20), 0)
        self.assertTrue(self.ended("first"))
        self.assertEqual(self.most_at_once(), 1)
        self.assertEqual(self.jobs(), [])

    def test_a_job_killed_while_waiting_leaves_the_queue(self):
        self.work("full", "first", 2)
        until(lambda: self.began("first"))
        waiting = self.work("full", "never", 0)
        self.waiting(1)
        waiting.kill()
        waiting.wait(10)
        self.assertEqual(self.work("full", "third", 0).wait(20), 0)
        self.assertFalse(self.began("never"))

    def test_stopping_a_job_stops_everything_it_started(self):
        shell = f"'{sys.executable}' -c 'import time; time.sleep(60)' & echo $! > '{self.root}/pid'; wait"
        job = self.turn("--as", "test", "/bin/sh", "-c", shell)
        pid = int(until(lambda: (self.root / "pid").exists() and (self.root / "pid").read_text().strip()))
        job.terminate()
        self.assertEqual(job.wait(20), 128 + signal.SIGTERM)
        until(lambda: not alive(pid))
        self.assertEqual(self.jobs(), [])

    def test_a_leftover_process_does_not_keep_the_place(self):
        shell = f"'{sys.executable}' -c 'import time; time.sleep(4)' >/dev/null 2>&1 &"
        self.assertEqual(self.turn("--as", "full", "/bin/sh", "-c", shell).wait(20), 0)
        before = time.monotonic()
        self.assertEqual(self.work("full", "next", 0).wait(20), 0)
        self.assertLess(time.monotonic() - before, 3)

    def test_quiet_waits_for_running_work_and_holds_what_comes_later(self):
        self.work("build", "before", 1.5)
        until(lambda: self.began("before"))
        quiet = self.turn("quiet", "1", "timings", "--", *self.command("quiet", 1))
        self.waiting(1)
        later = [self.work("build", "later", 0), self.work("test", "test", 0)]
        self.waiting(3)
        self.assertEqual([process.wait(20) for process in [quiet, *later]], [0, 0, 0])
        self.assertEqual(self.most_at_once_with("quiet"), 1)
        self.assertEqual([event[1] for event in self.events()][:4], ["before", "before", "quiet", "quiet"])

    def most_at_once_with(self, name):
        times = {event[0]: float(event[2]) for event in self.events() if event[1] == name}
        inside = {event[1] for event in self.events() if times["start"] <= float(event[2]) <= times["end"]}
        return len(inside)

    def test_quiet_ends_on_time_and_lets_its_command_finish(self):
        quiet = self.turn("quiet", "0.02", "timings", "--", *self.command("long", 4))
        until(lambda: self.began("long"))
        self.assertEqual(self.work("build", "next", 0).wait(20), 0)
        self.assertFalse(self.ended("long"))
        self.assertEqual(quiet.wait(20), 0)
        self.assertTrue(self.ended("long"))
        self.assertIn("quiet minutes are over", quiet.communicate()[1])

    def test_quiet_refuses_a_long_hold_or_no_reason(self):
        for arguments in (["60", "timings"], ["0", "timings"], ["5"], ["soon", "timings"], ["nan", "timings"], ["5", "x", "--"]):
            self.assertEqual(self.turn("quiet", *arguments).wait(20), 2, arguments)

    def test_the_exit_code_and_output_are_the_commands_own(self):
        job = self.turn("--as", "test", "/bin/sh", "-c", "echo out; echo err >&2; exit 7")
        self.assertEqual((job.communicate(timeout=20), job.returncode), (("out\n", "err\n"), 7))
        self.assertEqual(self.turn("--as", "test", "no-such-program").wait(20), 127)

    def test_a_turn_inside_a_turn_runs_at_once(self):
        inner = [sys.executable, SCRIPT, "--as", "full", "/bin/sh", "-c", "exit 3"]
        self.assertEqual(self.turn("--as", "full", *inner).wait(20), 3)
        self.assertEqual(self.turn("--as", "full", sys.executable, SCRIPT, "quiet", "1", "x").wait(20), 2)

    def test_an_interrupt_ignored_by_the_shell_works_in_the_command(self):
        check = "import signal,sys; sys.exit(signal.getsignal(signal.SIGINT) is signal.SIG_IGN)"
        job = self.turn("--as", "test", sys.executable, "-c", check, preexec_fn=lambda: signal.signal(signal.SIGINT, signal.SIG_IGN))
        self.assertEqual(job.wait(20), 0)

    def test_builds_in_one_folder_take_turns_and_let_others_pass(self):
        cargo = self.root / "tools" / "cargo"
        cargo.parent.mkdir()
        # Called as: cargo check|test -Z <name> -Z <seconds>. Compiling tests is instant.
        cargo.write_text(
            f"#!{sys.executable}\nimport sys\nif '--no-run' in sys.argv: sys.exit()\n"
            f"sys.argv=['', '{self.log}', sys.argv[3], sys.argv[5]]\n{WORK}\n"
        )
        cargo.chmod(0o755)

        def build(name, seconds, folder, action="check"):
            env = {"CARGO_TARGET_DIR": str(self.root / folder), "PATH": f"{cargo.parent}{os.pathsep}{os.environ['PATH']}"}
            return self.turn("cargo", action, "-Z", name, "-Z", str(seconds), env=env)

        first = build("first", 2.5, "a")
        until(lambda: self.began("first"))
        same = build("same", 0, "a")
        self.waiting(1)
        self.assertEqual(build("other", 0, "b").wait(20), 0)
        self.assertFalse(self.ended("first"))
        self.assertFalse(self.began("same"))
        self.assertEqual((first.wait(20), same.wait(20)), (0, 0))
        # Tests hold no test place while their folder is being built, and a
        # build may start in the folder while its tests run.
        tests = build("tests", 2.5, "a", "test")
        until(lambda: self.began("tests"))
        self.assertEqual(build("beside", 0, "a").wait(20), 0)
        self.assertFalse(self.ended("tests"))
        self.assertEqual(tests.wait(20), 0)

    def test_tests_wait_for_their_folder_without_holding_a_place(self):
        folder = self.root / "queue"
        builder = turn.Job(folder, "build", "builder", "a")
        self.addCleanup(builder.finish)
        self.assertEqual(builder.try_start(), [])
        tests = turn.Job(folder, "full", "tests", "a")
        self.addCleanup(tests.finish)
        self.assertEqual([job["label"] for job in tests.try_start()], ["builder"])
        other = turn.Job(folder, "full", "other", "b")
        self.addCleanup(other.finish)
        self.assertEqual(other.try_start(), [])
        builder.finish()
        self.assertEqual([job["label"] for job in tests.try_start()], ["other"])
        other.finish()
        self.assertEqual(tests.try_start(), [])

    def test_cargo_test_compiles_in_a_build_place_then_moves(self):
        tools = self.root / "tools"
        tools.mkdir()
        cargo = tools / "cargo"
        cargo.write_text(
            f"#!{sys.executable}\nimport json,os,subprocess,sys\n"
            f"kinds=[json.loads(open(f'{self.root}/queue/jobs/'+n).read())['kind'] for n in os.listdir('{self.root}/queue/jobs')]\n"
            "keep={k:os.environ.get(k) for k in ('RUST_TEST_THREADS','CARGO_BUILD_JOBS')}\n"
            f"open('{self.root}/calls','a').write(json.dumps([kinds,sys.argv[1:],keep])+'\\n')\n"
            "sys.exit('--no-run' in sys.argv and os.environ.get('BREAK')=='1')\n"
        )
        cargo.chmod(0o755)
        env = {"PATH": f"{tools}{os.pathsep}{os.environ['PATH']}"}
        self.assertEqual(self.turn("cargo", "test", "--lib", "x::", "--", "--nocapture", env=env).wait(20), 0)
        build, run = [json.loads(line) for line in (self.root / "calls").read_text().splitlines()]
        self.assertEqual(build[:2], [["build"], ["test", "--lib", "x::", "--no-run", "--", "--nocapture"]])
        self.assertEqual(run[:2], [["test"], ["test", "--lib", "x::", "--", "--nocapture"]])
        self.assertGreaterEqual(int(run[2]["RUST_TEST_THREADS"]), 2)
        self.assertEqual(build[2]["CARGO_BUILD_JOBS"], run[2]["CARGO_BUILD_JOBS"])
        # A build that fails is the end of it.
        self.assertEqual(self.turn("cargo", "test", env={**env, "BREAK": "1"}).wait(20), 1)
        self.assertEqual(len((self.root / "calls").read_text().splitlines()), 3)


def alive(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    return True


@unittest.skipUnless(sys.platform == "darwin" and shutil.which("git") == "/usr/bin/git", "needs Apple's Git")
class DirectGit(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()

    def git(self, program, *arguments):
        return subprocess.run([program, *arguments], cwd=self.root, capture_output=True, text=True)

    def test_it_does_what_apples_git_does(self):
        git = str(turn.direct_git(self.root / "queue") / "git")
        self.assertEqual(turn.direct_git(self.root / "queue"), Path(git).parent)
        self.assertEqual(sorted(os.listdir(Path(git).parent)), ["git"])
        for number, program in enumerate(["/usr/bin/git", git]):
            self.assertEqual(self.git(program, "init", "-q", f"r{number}").returncode, 0)
            self.assertEqual(self.git(program, "-C", f"r{number}", "submodule", "status").returncode, 0)
        hooks = [sorted(os.listdir(self.root / f"r{number}/.git/hooks")) for number in range(2)]
        self.assertEqual(*hooks)
        for question in (["--version"], ["config", "--system", "--list"], ["help", "-a"]):
            self.assertEqual(self.git(git, *question).stdout, self.git("/usr/bin/git", *question).stdout)

    def test_a_git_without_its_helpers_is_not_used(self):
        real = self.root / "usr/bin/git"
        real.parent.mkdir(parents=True)
        real.write_text(f"#!/bin/sh\necho {self.root}/nowhere\n")
        real.chmod(0o755)
        find, turn.first_line = turn.first_line, lambda *command: str(real) if "xcrun" in command[0] else find(*command)
        self.addCleanup(setattr, turn, "first_line", find)
        self.assertIsNone(turn.direct_git(self.root / "queue"))


class Commands(unittest.TestCase):
    def kinds(self, text):
        return [kind for kind, _ in turn.phases(text.split())]

    def test_what_each_command_needs(self):
        for text, kinds in {
            "cargo check --lib --tests": ["build"],
            "cargo +1.101.0 clippy --locked --all-targets -- -D warnings": ["build"],
            "cargo test --no-run --lib": ["build"],
            "cargo test": ["build", "full"],
            "cargo test --locked --all-targets --no-fail-fast": ["build", "full"],
            "cargo test --lib -- --test-threads 4 --skip workbench": ["build", "full"],
            "cargo test --lib -- --test-threads=4": ["build", "full"],
            "cargo test -j 4 --lib workbench::project": ["build", "test"],
            "cargo test --lib -- workbench::project --nocapture": ["build", "test"],
            "cargo test --test cli_stdout": ["build", "test"],
            "cargo test --bin pipeline-cli --lib": ["build", "full"],
            "npx vitest run": ["full"],
            "npx vitest run --maxWorkers 2": ["full"],
            "npx vitest run src/a.test.ts": ["test"],
            "npm test": ["full"],
            "npm test -- src/a.test.ts": ["test"],
            "npm run test": ["full"],
            "npm run test:rust": ["build", "full"],
            "npm run test:rust -- workbench::project::": ["build", "test"],
            "npm run test:rust -- --no-run": ["build"],
            "npm run build": ["build"],
            "npm run tauri build": ["build"],
            "npx tsc --noEmit": ["build"],
        }.items():
            self.assertEqual(self.kinds(text), kinds, text)

    def test_only_checks_use_the_parallel_compiler(self):
        def wrapper(*command, **extra):
            with patch.dict(os.environ, extra):
                for name in {"RUSTC_WRAPPER", "PIPELINE_SERIAL_CHECKS"} - set(extra):
                    os.environ.pop(name, None)
                return turn.environment("build", Path("."), list(command)).get("RUSTC_WRAPPER", "")

        for command in (["cargo", "check"], ["cargo", "clippy", "--locked"], ["cargo", "+1.101.0", "check"]):
            self.assertTrue(os.access(wrapper(*command), os.X_OK), command)
        for command in (["cargo", "build"], ["cargo", "test"], ["npm", "run", "check"]):
            self.assertEqual(wrapper(*command), "", command)
        self.assertEqual(wrapper("cargo", "check", PIPELINE_SERIAL_CHECKS="1"), "")

    @unittest.skipUnless(sys.platform == "darwin", "needs Apple's Python")
    def test_apples_python_starts_the_same_build_as_any_other(self):
        ask = "import json,os,sys; sys.path.insert(0, sys.argv[1]); import turn; from pathlib import Path; print(json.dumps([dict(os.environ), turn.environment('build', Path('.'), ['cargo', 'build'])]))"
        clean = {"PATH": "/usr/bin:/bin", "HOME": os.environ["HOME"]}
        before, after = json.loads(subprocess.check_output(["/usr/bin/python3", "-c", ask, str(Path(SCRIPT).parent)], env=clean, text=True))
        names = {"CPATH", "LIBRARY_PATH", "SDKROOT", "MANPATH"}
        self.assertEqual(names & set(before), names, "Apple's Python no longer adds these")
        self.assertEqual(names & set(after), set())
        self.assertEqual(after["PATH"], before["PATH"])

    def test_someones_own_compiler_settings_stay(self):
        sdk = "/Applications/Xcode.app/MacOSX.sdk"
        apple = {"CPATH": "/usr/local/include", "LIBRARY_PATH": "/usr/local/lib", "SDKROOT": sdk, "MANPATH": f"{sdk}/usr/share/man:"}
        self.assertEqual(turn.without_apple_python({**apple, "HOME": "/me"}), {"HOME": "/me"})
        for own in ({"CPATH": "/opt/include"}, {"SDKROOT": "/my/iPhoneOS.sdk"}, {"MANPATH": "/my/man"}):
            self.assertEqual(turn.without_apple_python({**apple, **own}), {**apple, **own})
        self.assertEqual(turn.without_apple_python({"SDKROOT": sdk}), {"SDKROOT": sdk})

    def test_an_unknown_command_has_to_say_what_it_needs(self):
        for text in ("cargo run", "npm run dev", "make", "npx prettier --check src", "cargo", "npx"):
            with self.assertRaises(turn.UsageError, msg=text):
                self.kinds(text)
        self.assertEqual(turn.phases(["make"], "build"), [("build", ["make"])])


def run_side_by_side():
    """Most tests wait on a queue of their own, so they can wait together."""
    suite = unittest.defaultTestLoader.loadTestsFromModule(sys.modules["__main__"])
    names = [test.id().split(".", 1)[1] for group in suite for test in group]

    def run(name):
        return subprocess.run([sys.executable, __file__, name], capture_output=True, text=True)

    with ThreadPoolExecutor(6) as pool:
        failed = [result.stderr for result in pool.map(run, names) if result.returncode]
    print("\n".join([*failed, f"{len(names)} tests, {len(failed)} failed"]))
    return bool(failed)


if __name__ == "__main__":
    unittest.main() if sys.argv[1:] else sys.exit(run_side_by_side())
