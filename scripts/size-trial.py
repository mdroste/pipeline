"""Temporary: compare two builds of the app by size and by reading a large project."""
import json, os, random, statistics, subprocess, sys, tempfile, time, zlib
from pathlib import Path

before, after = (Path(folder) for folder in sys.argv[1:3])
rounds = 9
random.seed(1)


def project(root):
    for name in ("code", "tables", "figures", "data", "sections"):
        (root / name).mkdir(parents=True)
    for i in range(300):
        lines = [f"* Script {i}", "clear all", f'use "data/panel{i % 60}.dta", clear']
        for j in range(120):
            lines += [f"gen x{j} = log(y{j}) if t>{j}", f"reghdfe y{j} x{j} i.t, absorb(id) vce(cluster id)", f"local b{j} = _b[x{j}]"]
            if j % 40 == 0:
                lines.append(f'esttab using "tables/t_{i}_{j}.tex", replace booktabs')
            if j % 60 == 0:
                lines.append(f'graph export "figures/f_{i}_{j}.pdf", replace')
        (root / f"code/s{i}.do").write_text("\n".join(lines))
        for j in (0, 40, 80):
            rows = "\n".join(f"Row {k} & {random.random():.3f} & {random.random():.3f}\\\\" for k in range(40))
            (root / f"tables/t_{i}_{j}.tex").write_text("\\begin{tabular}{lcc}\n" + rows + "\n\\end{tabular}\n")
        for j in (0, 60):
            (root / f"figures/f_{i}_{j}.pdf").write_bytes(b"%PDF-1.4\n%%EOF")
    for i in range(60):
        (root / f"data/panel{i}.dta").write_bytes(os.urandom(200000))
    for s in range(30):
        body = [f"\\section{{Section {s}}}"]
        for i in range(s * 10, s * 10 + 10):
            body.append(f"The estimates in Table~\\ref{{tab:{i}}} imply an elasticity of 0.31 (s.e. 0.05), as in \\citet{{smith{i}}}. " * 30)
            body += [f"\\begin{{table}}\\caption{{Table {i} {j}}}\\label{{tab:{i}}}\\input{{tables/t_{i}_{j}}}\\end{{table}}" for j in (0, 40, 80)]
            body.append(f"\\begin{{figure}}\\includegraphics{{figures/f_{i}_0.pdf}}\\caption{{F}}\\end{{figure}}")
        (root / f"sections/s{s}.tex").write_text("\n\n".join(body))
    inputs = "\n".join(f"\\input{{sections/s{s}}}" for s in range(30))
    (root / "main.tex").write_text("\\documentclass{article}\\begin{document}\n" + inputs + "\n\\bibliography{refs}\\end{document}")
    (root / "refs.bib").write_text("\n".join(f"@article{{smith{i},title={{T {i}}},author={{Smith, A}},year={{2001}},journal={{J}}}}" for i in range(300)))


def program(folder):
    path = next(p for p in folder.iterdir() if p.name in ("pipeline-gui", "pipeline-gui.exe")).resolve()
    path.chmod(0o755)
    return path


def notes(folder):
    pairs = [line.split(None, 2) for line in (folder / "sizes.txt").read_text().splitlines()]
    return {"build": next((int(p[1]) for p in pairs if p[0] == "build_seconds"), 0), "installer": next((int(p[1]) for p in pairs if p[0] == "installer"), 0)}


def mb(value):
    return f"{value / 1e6:.1f} MB" if value else "none"


failed = False
with tempfile.TemporaryDirectory() as temporary:
    root, home = Path(temporary, "project"), Path(temporary, "home")
    project(root)
    home.mkdir()
    env = {**os.environ, "HOME": str(home), "CFFIXED_USER_HOME": str(home), "USERPROFILE": str(home), "LOCALAPPDATA": str(home), "APPDATA": str(home)}
    programs = [program(before), program(after)]
    rows = [("Program", *(p.stat().st_size for p in programs)), ("Program, compressed", *(len(zlib.compress(p.read_bytes(), 6)) for p in programs)), ("Installer", notes(before)["installer"], notes(after)["installer"])]
    print("| | Before | After |\n| --- | --- | --- |")
    for name, a, b in rows:
        print(f"| {name} | {mb(a)} | {mb(b)} |")
    print(f"| Compile | {notes(before)['build']} s | {notes(after)['build']} s |")
    for name, args in {"Project map": ["project", "map", str(root), "--json"], "Project checks": ["project", "checks", str(root), "--json"], "Start and show help": ["--help"]}.items():
        times, outputs = ([], []), [None, None]
        for _ in range(rounds):
            for which in (0, 1):
                start = time.perf_counter()
                done = subprocess.run([str(programs[which]), "--pipeline-cli", *args], env=env, capture_output=True, timeout=120)
                times[which].append(time.perf_counter() - start)
                outputs[which] = (done.returncode, len(done.stdout))
        a, b = (statistics.median(t) for t in times)
        same = outputs[0] == outputs[1] and outputs[0][1] > 0
        failed |= not same
        print(f"| {name} | {a:.3f} s | {b:.3f} s ({(b / a - 1) * 100:+.0f}%), exit {outputs[1][0]}, {'same output' if same else f'OUTPUT DIFFERS {outputs}'} |")
sys.exit(failed)
