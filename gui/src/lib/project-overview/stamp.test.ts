import { expect, it } from "vitest";
import { makeProjectHome } from "../../test/projectSurfaceFixtures";
import { projectSignalsStamp } from "./stamp";

it("ignores a folder check that found no change", () => {
  const before = makeProjectHome();
  const after = makeProjectHome();
  after.inventory!.revision = 2;
  after.inventory!.updatedAt = "later";
  after.inventory!.body.capturedAt = "later";
  expect(projectSignalsStamp(after)).toBe(projectSignalsStamp(before));
});

it("changes when a file or a project record changes", () => {
  const before = projectSignalsStamp(makeProjectHome());
  const edited = makeProjectHome();
  edited.inventory!.body.files[0].hash = "edited";
  expect(projectSignalsStamp(edited)).not.toBe(before);
  const saved = makeProjectHome();
  saved.settings.revision = 5;
  expect(projectSignalsStamp(saved)).not.toBe(before);
});
