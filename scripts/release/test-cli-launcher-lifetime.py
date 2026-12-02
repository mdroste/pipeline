"""Terminating the launcher must reap its engine and grandchildren, releasing pipes and files."""
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time

launcher = pathlib.Path(sys.argv[1]).resolve()
host = r'''
use std::os::windows::fs::OpenOptionsExt;
fn main() {
    let grandchild = std::env::args().any(|a| a == "grandchild");
    let name = if grandchild { "grandchild" } else { "engine" };
    let _lock = std::fs::OpenOptions::new().write(true).create(true).truncate(true)
        .share_mode(0).open(format!("{name}.lock")).unwrap();
    if !grandchild {
        std::process::Command::new(std::env::current_exe().unwrap()).arg("grandchild").spawn().unwrap();
    }
    std::fs::write(format!("{name}.ready"), "ready").unwrap();
    // Finite even if a regression leaves this fixture orphaned.
    std::thread::sleep(std::time::Duration::from_secs(10));
    std::fs::write(format!("{name}.continued"), "unexpected").unwrap();
}
'''
with tempfile.TemporaryDirectory(prefix="pipeline launcher lifetime ") as temporary:
    directory = pathlib.Path(temporary)
    shutil.copyfile(launcher, directory / "pipeline-cli.exe")
    source = directory / "host.rs"
    source.write_text(host)
    subprocess.run(["rustc", "--edition=2021", str(source), "-o", str(directory / "pipeline-gui.exe")], check=True)
    child = subprocess.Popen([str(directory / "pipeline-cli.exe")], cwd=directory,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        deadline = time.monotonic() + 5
        while not all((directory / f"{name}.ready").exists() for name in ["engine", "grandchild"]):
            assert child.poll() is None, "launcher failed before starting its engine"
            assert time.monotonic() < deadline, "engine/grandchild did not start"
            time.sleep(0.01)
        child.terminate()
        child.wait(timeout=3)
        # Inherited streams cannot reach EOF while either descendant holds them.
        child.communicate(timeout=3)
        for name in ["engine", "grandchild"]:
            with (directory / f"{name}.lock").open("ab"):
                pass
            assert not (directory / f"{name}.continued").exists()
    finally:
        if child.poll() is None:
            child.kill()
        child.wait(timeout=3)
        # On a regression the finite synthetic descendants exit after 10 sec.
        try:
            child.communicate(timeout=12)
        except subprocess.TimeoutExpired:
            raise AssertionError("synthetic descendants did not terminate")
    print("Windows launcher termination reaped engine and grandchild; pipes and locks released")
