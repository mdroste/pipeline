import type { ProfileSummary } from "./workflowTypes";

const slugify = (name: string) =>
  name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");

/** `base`, or the first free "base (N)", among the saved workflow names and IDs. */
export function uniqueProfileName(
  base: string,
  profiles: ProfileSummary[],
): string {
  const names = new Set(profiles.map((profile) => profile.name.toLowerCase()));
  const ids = new Set(profiles.map((profile) => profile.id));
  const available = (name: string) =>
    !names.has(name.toLowerCase()) && !ids.has(slugify(name));
  if (available(base)) return base;
  for (let copy = 2; copy < 1_000; copy += 1) {
    const candidate = `${base} (${copy})`;
    if (available(candidate)) return candidate;
  }
  return `${base} ${Date.now()}`;
}

/** The suggested name for a copy: "My Paper Review" for a built-in, which
 *  reads as the researcher's own version, and "X copy" for anything else. */
export function copyName(
  source: ProfileSummary | undefined,
  profiles: ProfileSummary[],
): string {
  const name = source?.name ?? "Workflow";
  return uniqueProfileName(
    source?.builtin ? `My ${name}` : `${name} copy`,
    profiles,
  );
}

/** Why `name` can't be used for a workflow other than `except`, or null. */
export function profileNameProblem(
  name: string,
  profiles: ProfileSummary[],
  except?: string,
): string | null {
  const taken = profiles.find(
    (profile) =>
      profile.id !== except &&
      profile.name.toLowerCase() === name.trim().toLowerCase(),
  );
  return taken ? `A workflow named “${taken.name}” already exists.` : null;
}
