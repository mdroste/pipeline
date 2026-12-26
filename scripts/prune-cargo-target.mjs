import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Cargo never deletes a build it has superseded. Every version bump, Cargo.lock
// update, toolchain change or new feature/profile combination gives the app
// crate a new hash, so `target/` gains another copy of the app and of every
// dependency whose hash changed. This prunes those copies using Cargo's own
// fingerprints: it keeps the newest build of each configuration, anything
// built recently, and every unit those builds link against.
//
// Cargo 1.101 changed where a build goes. Both places are read, because a folder
// that saw both versions holds both:
//   before  <profile>/.fingerprint/<package>-<hash>, with its outputs in deps,
//           examples and build under names that end in the same hash
//   now     <profile>/build/<package>/<hash>, with fingerprint, out and run inside

const DAY_MS = 24 * 60 * 60 * 1000;
export const DEFAULT_KEEP_DAYS = 3;
export const DEFAULT_CONFIG_DAYS = 14;
const UNIT_DIR = /^(.+)-([0-9a-f]{16})$/;
const UNIT_HASH = /^[0-9a-f]{16}$/;
const HASHED_OUTPUT = /^(.+)-([0-9a-f]{16})(\..*)?$/;
// Binaries keep an unhashed name in deps/ on some platforms. The app's library
// is a plain `lib`, so other unhashed files there are leftovers.
const BINARY_OUTPUT_EXTENSIONS = new Set(["", ".exe", ".pdb", ".d", ".dSYM", ".dwp"]);
const OUTPUT_FOLDERS = ["deps", "examples", "build", ".fingerprint"];

function lstat(file) {
  try {
    return fs.lstatSync(file);
  } catch (error) {
    if (error.code === "ENOENT") return null;
    throw error;
  }
}

function realDirectories(dir) {
  if (!lstat(dir)?.isDirectory()) return [];
  return fs.readdirSync(dir, { withFileTypes: true }).filter((entry) => entry.isDirectory() && !entry.isSymbolicLink());
}

function newestTime(file) {
  const stat = lstat(file);
  if (!stat) return 0;
  let time = stat.mtimeMs;
  if (stat.isDirectory()) {
    for (const entry of fs.readdirSync(file)) time = Math.max(time, lstat(path.join(file, entry))?.mtimeMs ?? 0);
  }
  return time;
}

function sizeOf(file) {
  const stat = lstat(file);
  if (!stat) return 0;
  if (!stat.isDirectory()) return stat.size;
  return fs.readdirSync(file).reduce((total, entry) => total + sizeOf(path.join(file, entry)), 0);
}

// Fingerprints hold u64 values, which JSON.parse would round.
export function parseFingerprint(text) {
  return JSON.parse(text.replace(/([:,[]\s*)(\d{15,})(?=\s*[,\]}])/g, '$1"$2"'));
}

// Cargo writes a unit's fingerprint to disk as little-endian hex.
function fingerprintHex(value) {
  const bytes = Buffer.alloc(8);
  bytes.writeBigUInt64LE(BigInt(value));
  return bytes.toString("hex");
}

// The units that keep everything in one folder: build/<package>/<hash>.
function unitFolders(profileDir) {
  const build = path.join(profileDir, "build");
  return realDirectories(build).flatMap((pkg) => realDirectories(path.join(build, pkg.name))
    .filter((entry) => UNIT_HASH.test(entry.name))
    .map((entry) => {
      const folder = path.join(build, pkg.name, entry.name);
      const fingerprint = path.join(folder, "fingerprint");
      return { pkg: pkg.name, hash: entry.name, folder, fingerprint: lstat(fingerprint)?.isDirectory() ? fingerprint : null };
    }));
}

function isProfileDirectory(dir) {
  return Boolean(lstat(path.join(dir, ".fingerprint"))?.isDirectory()) || unitFolders(dir).some((unit) => unit.fingerprint);
}

function profileDirectories(target) {
  const found = [];
  for (const entry of realDirectories(target)) {
    const dir = path.join(target, entry.name);
    if (isProfileDirectory(dir)) {
      found.push(dir);
      continue;
    }
    // Cross-compiled output lives under target/<triple>/<profile>.
    for (const inner of realDirectories(dir)) {
      const nested = path.join(dir, inner.name);
      if (isProfileDirectory(nested)) found.push(nested);
    }
  }
  return found;
}

function readProfile(profileDir, units, unitDirs, corrupt) {
  const fingerprints = path.join(profileDir, ".fingerprint");
  for (const entry of realDirectories(fingerprints)) {
    const match = UNIT_DIR.exec(entry.name);
    if (match) readUnit({ profileDir, pkg: match[1], hash: match[2], dir: path.join(fingerprints, entry.name) }, units, unitDirs, corrupt);
  }
  for (const { pkg, hash, fingerprint } of unitFolders(profileDir)) {
    if (fingerprint) readUnit({ profileDir, pkg, hash, dir: fingerprint }, units, unitDirs, corrupt);
  }
}

function readUnit({ profileDir, pkg, hash, dir }, units, unitDirs, corrupt) {
  const unitDir = { profileDir, hash, time: newestTime(dir) };
  unitDirs.push(unitDir);
  for (const file of fs.readdirSync(dir).filter((name) => name.endsWith(".json"))) {
    const kind = file.slice(0, -".json".length);
    const jsonPath = path.join(dir, file);
    const hashPath = path.join(dir, kind);
    let json;
    let deps;
    try {
      json = parseFingerprint(fs.readFileSync(jsonPath, "utf8"));
      // Each entry ends with the dependency's fingerprint.
      deps = json.deps.map((dep) => fingerprintHex(dep.at(-1)));
    } catch {
      corrupt.push({ file: jsonPath, unitDir });
      continue;
    }
    const hashText = lstat(hashPath) ? fs.readFileSync(hashPath, "utf8").trim() : "";
    units.push({
      unitDir,
      pkg,
      kind,
      group: JSON.stringify([profileDir, pkg, kind, json.features, String(json.profile), String(json.compile_kind)]),
      config: JSON.stringify([profileDir, pkg, kind]),
      fingerprint: /^[0-9a-f]{16}$/.test(hashText) ? hashText : "",
      time: Math.max(lstat(jsonPath).mtimeMs, lstat(hashPath)?.mtimeMs ?? 0),
      deps,
    });
  }
}

function liveUnits(units, now, keepDays, configDays) {
  const recent = (time) => now - time < keepDays * DAY_MS;
  const byFingerprint = new Map();
  for (const unit of units) {
    if (!unit.fingerprint) continue;
    if (!byFingerprint.has(unit.fingerprint)) byFingerprint.set(unit.fingerprint, []);
    byFingerprint.get(unit.fingerprint).push(unit);
  }
  const referenced = new Set();
  for (const unit of units) {
    for (const dep of unit.deps) for (const target of byFingerprint.get(dep) ?? []) referenced.add(target);
  }

  // Roots are what nothing else links against: test binaries, executables,
  // check results, and stray leftovers. One group is one configuration of one
  // root; its older members are earlier generations of the same build.
  const groups = new Map();
  for (const unit of units.filter((candidate) => !referenced.has(candidate))) {
    if (!groups.has(unit.group)) groups.set(unit.group, []);
    groups.get(unit.group).push(unit);
  }
  const newestConfig = new Map();
  for (const members of groups.values()) {
    members.sort((a, b) => b.time - a.time);
    const current = newestConfig.get(members[0].config);
    if (!current || members[0].time > current[0].time) newestConfig.set(members[0].config, members);
  }

  const live = new Set();
  const queue = [];
  const mark = (unit) => {
    if (live.has(unit)) return;
    live.add(unit);
    queue.push(unit);
  };
  for (const members of groups.values()) {
    // The latest configuration of each test, binary or example is kept however
    // old it is, so an idle checkout keeps its cache. Other configurations
    // (features, profiles), and libraries nothing links against any more, go
    // once nobody has built them for a while.
    const product = !/^(lib|build-script|run-build-script)-/.test(members[0].kind);
    const latest = product && newestConfig.get(members[0].config) === members;
    if (latest || now - members[0].time < configDays * DAY_MS) mark(members[0]);
  }
  // Anything built or started recently stays with what it links against: a
  // build that failed part way has new dependencies nothing references yet.
  for (const unit of units) if (recent(Math.max(unit.time, unit.unitDir.time))) mark(unit);
  while (queue.length > 0) {
    // A reference to a unit that was rebuilt in place since names a
    // fingerprint that no longer exists. Only the app's own crate is rebuilt
    // that way, and its newest builds reference the current copy.
    for (const dep of queue.pop().deps) byFingerprint.get(dep)?.forEach(mark);
  }
  return live;
}

function binaryStems(units) {
  const stems = new Set();
  for (const { kind } of units) {
    const match = /^(?:bin|example)-(.+)$/.exec(kind);
    if (match) stems.add(match[1].replaceAll("-", "_"));
  }
  return stems;
}

function isBinaryOutput(name, stems) {
  for (const stem of stems) {
    if (name === stem || (name.startsWith(`${stem}.`) && BINARY_OUTPUT_EXTENSIONS.has(name.slice(stem.length)))) return true;
  }
  return false;
}

export function planPrune(target, { now = Date.now(), keepDays = DEFAULT_KEEP_DAYS, configDays = DEFAULT_CONFIG_DAYS } = {}) {
  const stat = lstat(target);
  if (!stat) return { target, removals: [] };
  if (stat.isSymbolicLink() || !stat.isDirectory()) throw new Error(`Refusing to prune ${target}: not a real directory.`);
  const tag = lstat(path.join(target, "CACHEDIR.TAG")) ? fs.readFileSync(path.join(target, "CACHEDIR.TAG"), "utf8") : "";
  if (!tag.includes("cargo")) throw new Error(`Refusing to prune ${target}: no Cargo CACHEDIR.TAG.`);

  const units = [];
  const unitDirs = [];
  const corrupt = [];
  const profiles = profileDirectories(target);
  for (const profileDir of profiles) readProfile(profileDir, units, unitDirs, corrupt);
  const recent = (time) => now - time < keepDays * DAY_MS;
  const unreadable = corrupt.find(({ unitDir }) => !recent(unitDir.time));
  if (unreadable) throw new Error(`Can't read Cargo fingerprint ${unreadable.file}; nothing was removed.`);

  const live = liveUnits(units, now, keepDays, configDays);
  const removals = [];
  const stems = binaryStems(units);
  for (const profileDir of profiles) {
    const known = new Set();
    const keep = new Set();
    for (const unitDir of unitDirs.filter((dir) => dir.profileDir === profileDir)) {
      known.add(unitDir.hash);
      if (recent(unitDir.time)) keep.add(unitDir.hash);
    }
    for (const unit of live) if (unit.unitDir.profileDir === profileDir) keep.add(unit.unitDir.hash);
    for (const corruptUnit of corrupt) if (corruptUnit.unitDir.profileDir === profileDir) keep.add(corruptUnit.unitDir.hash);

    for (const folder of OUTPUT_FOLDERS) {
      const dir = path.join(profileDir, folder);
      if (!lstat(dir)?.isDirectory()) continue;
      for (const name of fs.readdirSync(dir)) {
        const file = path.join(dir, name);
        const hashed = HASHED_OUTPUT.exec(name);
        let reason;
        if (hashed) {
          if (keep.has(hashed[2])) continue;
          reason = known.has(hashed[2]) ? "superseded" : "orphaned";
        } else if (folder === "deps" || folder === "examples") {
          if (isBinaryOutput(name, stems)) continue;
          reason = "leftover";
        } else {
          continue;
        }
        if (!recent(newestTime(file))) removals.push({ file, reason });
      }
    }
    for (const { hash, folder, fingerprint } of unitFolders(profileDir)) {
      if (keep.has(hash) || recent(newestTime(folder))) continue;
      removals.push({ file: folder, reason: fingerprint ? "superseded" : "orphaned", fingerprint });
    }
    // Incremental caches only speed up rebuilds of the crate they belong to.
    const incremental = path.join(profileDir, "incremental");
    for (const entry of realDirectories(incremental)) {
      const file = path.join(incremental, entry.name);
      if (!recent(newestTime(file))) removals.push({ file, reason: "incremental" });
    }
  }
  // Outputs go before fingerprints: if a removal fails part way, Cargo sees
  // missing outputs and rebuilds rather than trusting a half-deleted unit.
  const fingerprintFolder = `${path.sep}.fingerprint${path.sep}`;
  removals.sort((a, b) => Number(a.file.includes(fingerprintFolder)) - Number(b.file.includes(fingerprintFolder)));
  for (const removal of removals) removal.bytes = sizeOf(removal.file);
  return { target, removals };
}

export function applyPrune(plan) {
  let removedBytes = 0;
  const failed = [];
  for (const removal of plan.removals) {
    try {
      // A unit's own folder loses its fingerprint first. Cargo rebuilds a unit
      // without one, but would trust one whose build script lost some files.
      if (removal.fingerprint) fs.rmSync(removal.fingerprint, { recursive: true, force: true });
      fs.rmSync(removal.file, { recursive: true, force: true });
      removedBytes += removal.bytes;
    } catch (error) {
      // A running build can hold its files open on Windows.
      failed.push({ ...removal, error: error.code ?? error.message });
    }
  }
  return { removedBytes, failed };
}

function formatSize(bytes) {
  return bytes >= 1024 ** 3 ? `${(bytes / 1024 ** 3).toFixed(1)} GB` : `${Math.round(bytes / 1024 ** 2)} MB`;
}

const REASONS = {
  superseded: "superseded builds",
  orphaned: "outputs with no Cargo fingerprint",
  incremental: "stale incremental caches",
  leftover: "leftover compiler files",
};

export function pruneCargoTarget(target, { apply = false, quiet = false, verbose = false, log = console.log, ...options } = {}) {
  const plan = planPrune(target, options);
  const total = plan.removals.reduce((sum, removal) => sum + removal.bytes, 0);
  const label = path.relative(process.cwd(), target) || target;
  if (!quiet) {
    if (!apply) log("Preview only. Pass --apply to delete.");
    log(`${apply ? "Removing" : "Would remove"} ${formatSize(total)} from ${label}.`);
    for (const reason of Object.keys(REASONS)) {
      const matching = plan.removals.filter((removal) => removal.reason === reason);
      if (matching.length === 0) continue;
      const bytes = matching.reduce((sum, removal) => sum + removal.bytes, 0);
      log(`  ${formatSize(bytes).padStart(9)}  ${matching.length} ${REASONS[reason]}`);
    }
    if (verbose) for (const removal of plan.removals) log(`  ${removal.reason}: ${path.relative(target, removal.file)}`);
  }
  if (!apply) return { plan, removedBytes: 0, failed: [] };
  const result = applyPrune(plan);
  if (result.failed.length > 0) log(`Skipped ${result.failed.length} item(s) in use by a running build; the next prune retries them.`);
  if (quiet && result.removedBytes >= 1024 ** 2) log(`Pruned ${formatSize(result.removedBytes)} of old Rust build output from ${label}.`);
  return { plan, ...result };
}

const USAGE = "Usage: node scripts/prune-cargo-target.mjs [--apply] [--quiet] [--verbose] [--keep-days N] [--target-dir DIR]";

function parseArgs(args, root) {
  const options = { target: path.join(root, "gui", "src-tauri", "target") };
  for (let index = 0; index < args.length; index += 1) {
    const arg = args[index];
    if (arg === "--apply" || arg === "--quiet" || arg === "--verbose") options[arg.slice(2)] = true;
    else if (arg === "--keep-days" && /^\d+(\.\d+)?$/.test(args[index + 1] ?? "")) options.keepDays = Number(args[++index]);
    else if (arg === "--target-dir" && args[index + 1]) options.target = path.resolve(args[++index]);
    else throw new Error(USAGE);
  }
  return options;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  let options;
  try {
    options = parseArgs(process.argv.slice(2), root);
    pruneCargoTarget(options.target, options);
  } catch (error) {
    // The dev build runs this with --quiet first; a pruning problem must not
    // stop the app from starting.
    if (options?.quiet) console.warn(`Skipped pruning Rust build output: ${error.message}`);
    else {
      console.error(error.message);
      process.exitCode = 1;
    }
  }
}
