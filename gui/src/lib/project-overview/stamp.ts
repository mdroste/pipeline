import type { ProjectHome } from "../projectTypes";

/**
 * A change key for the Overview's status sources. Every project read returns a
 * new object, and every folder check writes a new inventory record even when
 * no file changed, so neither identity nor the inventory's revision says
 * whether anything changed. The key keeps the project data but drops the
 * inventory's record and capture time, so a quiet check does not reload Git
 * status, review history and ledgers.
 */
export function projectSignalsStamp(home: ProjectHome): string {
  const { inventory, ...rest } = home;
  return JSON.stringify({
    ...rest,
    inventory: inventory && {
      rootIdentity: inventory.body.rootIdentity,
      files: inventory.body.files,
      warnings: inventory.body.warnings,
      complete: inventory.body.complete,
    },
  });
}
