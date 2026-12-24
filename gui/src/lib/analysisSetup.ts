import { adapterTemplate, type ExecutionAdapter } from "./workbench/toolchains";
import type { ExecutionProfile } from "./workbench/executionTypes";

export function scriptAdapter(path: string): ExecutionAdapter | null {
  const extension = path.split(".").at(-1)?.toLowerCase();
  return (
    (
      {
        py: "python",
        r: "r",
        do: "stata",
        jl: "julia",
        ipynb: "notebook",
        typ: "typst",
        qmd: "quarto",
        rmd: "quarto",
      } as Record<string, ExecutionAdapter>
    )[extension ?? ""] ?? null
  );
}

/** The saved profile that runs `path`: the one tested last, preferring those
 * whose test passed. */
export function profileFor(profiles: ExecutionProfile[], path: string) {
  const matching = profiles.filter((profile) => profile.entrypoint === path);
  const tested = matching.filter((profile) => profile.testStatus === "passed");
  return (
    [...(tested.length ? tested : matching)].sort((a, b) =>
      (b.testedAt ?? "").localeCompare(a.testedAt ?? ""),
    )[0] ?? null
  );
}

export function scriptSetup(path: string, platform: string) {
  const adapter = scriptAdapter(path);
  if (!adapter)
    throw new Error(
      "Choose a Python, R, Stata, Julia, Jupyter, Quarto, or Typst source.",
    );
  const template = adapterTemplate(adapter, platform);
  const base = path.replace(/\.[^.]+$/, "");
  const replacements: Record<string, string> = {
    "analysis.py": path,
    "analysis.R": path,
    "analysis.jl": path,
    "main.do": path,
    "analysis.ipynb": path,
    "analysis.executed.ipynb": `${base}.executed.ipynb`,
    "main.typ": path,
    "main.pdf": `${base}.pdf`,
    "report.qmd": path,
    "report.html": `${base}.html`,
    // Stata writes its batch log in the working directory.
    "main.log": `${base.split(/[\\/]/).at(-1)}.log`,
  };
  const argv = template.argv.map((value) => replacements[value] ?? value);
  if (adapter === "notebook") {
    argv[argv.indexOf("--output") + 1] =
      `${base.split("/").at(-1)}.executed.ipynb`;
    argv.splice(
      argv.length - 1,
      0,
      "--output-dir",
      path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : ".",
    );
  }
  return {
    adapter,
    argv,
    outputs: template.outputs.map((value) => replacements[value] ?? value),
  };
}

export function declaredFileHashes(manifest: Record<string, unknown>): string {
  const files = Array.isArray(manifest.files) ? manifest.files : [];
  return JSON.stringify(
    files
      .map((file) => [
        file.path,
        file.contentHash ?? null,
        Boolean(file.missing),
        file.unavailable ?? null,
      ])
      .sort((a, b) => String(a[0]).localeCompare(String(b[0]))),
  );
}
