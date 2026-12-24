"""Private, project-scoped Python process for the Files editor."""
import ast
import builtins
import linecache
import types
import weakref
import hashlib
import json
import os
import signal
import sys
import threading
import time
import traceback
from pathlib import Path

scratch = Path(__file__).resolve().parent
root = Path.cwd()
sys.path[0] = str(root)
main = types.ModuleType("__main__")
sys.modules["__main__"] = main
scope = vars(main)
os.environ["MPLBACKEND"] = "Agg"
seen = weakref.WeakKeyDictionary()
plots = []


def snapshot(figure):
    if len(plots) >= 6:
        return
    target = scratch / f"{step}-{len(plots)}.png"
    try:
        save_figure(figure, target, format="png")
        with target.open("rb") as image:
            digest = hashlib.sha256()
            for chunk in iter(lambda: image.read(65536), b""):
                digest.update(chunk)
        if seen.get(figure) == digest.digest():
            target.unlink()
        else:
            seen[figure] = digest.digest()
            plots.append(target)
    except Exception as error:
        print("Could not preview a figure:", error, file=sys.stderr)


def save_and_preview(figure, *args, **kwargs):
    result = save_figure(figure, *args, **kwargs)
    snapshot(figure)
    return result


def capture(*args, **kwargs):
    plt = sys.modules.get("matplotlib.pyplot")
    if not plt:
        return
    active = plt.gcf() if plt.get_fignums() else None
    try:
        for number in plt.get_fignums():
            figure = plt.figure(number)
            if len(plots) >= 6:
                print("Only the first six figures are shown.", file=sys.stderr)
                break
            snapshot(figure)
    finally:
        if active is not None:
            plt.figure(active.number)


# Patch the backend when pyplot is first imported. Do not import matplotlib
# for scripts that do not use it. Capture show() even if followed by close().
original_import = builtins.__import__


def load(name, *args, **kwargs):
    global save_figure
    result = original_import(name, *args, **kwargs)
    plt = sys.modules.get("matplotlib.pyplot")
    if plt and "show" in vars(plt) and builtins.__import__ is load:
        builtins.__import__ = original_import
        save_figure = plt.Figure.savefig
        plt.Figure.savefig = save_and_preview
        plt.show = capture
    return result


def parse(source, code, line, path):
    """Parse a selection as it stands, or as part of the block it is in."""
    try:
        return ast.parse(source, path)
    except IndentationError as error:
        problem = error
    if line > 1:
        # The added line takes the place of the one above the selection, so line
        # numbers and the text of long strings stay as they were.
        try:
            tree = ast.parse("\n" * (line - 2) + "if 1:\n" + code, path)
        except IndentationError:
            raise problem from None
        if not tree.body[0].orelse:
            tree.body[:1] = tree.body[0].body
            return tree
    raise problem


running = False


def interrupt(*_):
    """Stop the researcher's code once, and never the loop that waits for it."""
    global running
    if running:
        running = False
        raise KeyboardInterrupt


def watch_for_interrupt():
    """Windows has no signal to send from another process without a console."""
    while True:
        try:
            (scratch / "interrupt").unlink()
            signal.raise_signal(signal.SIGINT)
        except OSError:
            pass
        time.sleep(0.1)


if os.name == "nt":
    threading.Thread(target=watch_for_interrupt, daemon=True).start()

builtins.__import__ = load
# One pair of streams serves the whole session, so a logger or progress bar made
# in one command still works in the next. What changes is the file behind them,
# which programs started by a command inherit too. Between commands they point at
# the pipes the interpreter was started with.
stdout, stderr = sys.stdout, sys.stderr
for stream in (stdout, stderr):
    stream.reconfigure(encoding="utf-8", errors="backslashreplace", line_buffering=True)
idle = [os.dup(1), os.dup(2)]
try:
    # Compiled solvers hold back what they print until C flushes it.
    import ctypes

    flush_compiled = ctypes.CDLL(None).fflush
except (ImportError, OSError, TypeError, AttributeError):
    flush_compiled = None


def usable(stream, number):
    """The session's stream, or a new one where the researcher's code closed it."""
    if not stream.closed:
        return stream
    return open(
        number, "w", 1, encoding="utf-8", errors="backslashreplace", closefd=False
    )


def redirect(targets):
    for stream in (stdout, stderr):
        try:
            stream.flush()
        except ValueError:
            pass  # The researcher's code closed it.
    if flush_compiled:
        flush_compiled(None)
    for number, target in zip((1, 2), targets):
        os.dup2(target, number)


beside = str(root)
step = 0
while True:
    step += 1
    request = scratch / f"{step}.run"
    while not request.exists():
        if (scratch / "stop").exists() or not scratch.exists():
            sys.exit(0)
        time.sleep(0.08)
    info = json.loads(request.read_text(encoding="utf8"))
    path = root / info["path"]
    # As when Python starts the script itself: modules beside it come first.
    if str(path.parent) != beside:
        if beside != str(root) and beside in sys.path:
            sys.path.remove(beside)
        beside = str(path.parent)
        if beside != str(root):
            sys.path.insert(0, beside)
    scope["__file__"] = str(path)
    sys.argv = [str(path)]
    plots.clear()
    ok = True
    with (scratch / f"{step}.log").open("ab", buffering=0) as output:
        redirect([output.fileno()] * 2)
        stdout, stderr = usable(stdout, 1), usable(stderr, 2)
        sys.stdout, sys.stderr = stdout, stderr
        signal.signal(signal.SIGINT, interrupt)
        try:
            running = True
            source = "\n" * (info["line"] - 1) + info["code"]
            linecache.cache[str(path)] = (len(source), None, source.splitlines(True), str(path))
            tree = parse(source, info["code"], info["line"], str(path))
            if info["interactive"] and tree.body and isinstance(tree.body[-1], ast.Expr):
                last = tree.body.pop().value
                exec(compile(tree, str(path), "exec"), scope)
                value = eval(compile(ast.Expression(last), str(path), "eval"), scope)
                if value is not None:
                    sys.displayhook(value)
            else:
                exec(compile(tree, str(path), "exec"), scope)
            running = False
        except BaseException as error:
            running = False
            ok = isinstance(error, SystemExit) and not error.code
            if not ok:
                traceback.print_exc()
        finally:
            linecache.cache.pop(str(path), None)
        try:
            capture()
        except Exception:
            print("Could not capture a figure.", file=sys.stderr)
            traceback.print_exc()
        redirect(idle)
    (scratch / f"{step}.{'ok' if ok else 'err'}").touch()
