import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";

// Files under `root` that Git tracks or would add (untracked files that
// .gitignore doesn't exclude), relative to `root` with forward slashes on every
// platform. Tracked files deleted from the working tree are left out.
export function repositoryFiles(root) {
  const listed = execFileSync(
    "git",
    ["ls-files", "--cached", "--others", "--exclude-standard", "-z"],
    { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
  ).split("\0");
  return [...new Set(listed)].filter((file) => file && existsSync(resolve(root, file)));
}
