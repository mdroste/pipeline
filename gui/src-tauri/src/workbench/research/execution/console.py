"""Private, project-scoped Python process for the Files editor."""
import ast
import builtins
import contextlib
import linecache
import types
import weakref
import hashlib
import json
import os
import sys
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


builtins.__import__ = load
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
    scope["__file__"] = str(path)
    sys.argv = [str(path)]
    plots.clear()
    ok = True
    with (scratch / f"{step}.log").open("w", encoding="utf8", buffering=1) as output:
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
            try:
                source = "\n" * (info["line"] - 1) + info["code"]
                linecache.cache[str(path)] = (len(source), None, source.splitlines(True), str(path))
                tree = ast.parse(source, str(path))
                if info["interactive"] and tree.body and isinstance(tree.body[-1], ast.Expr):
                    last = tree.body.pop().value
                    exec(compile(tree, str(path), "exec"), scope)
                    value = eval(compile(ast.Expression(last), str(path), "eval"), scope)
                    if value is not None:
                        sys.displayhook(value)
                else:
                    exec(compile(tree, str(path), "exec"), scope)
            except BaseException as error:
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
    (scratch / f"{step}.{'ok' if ok else 'err'}").touch()
