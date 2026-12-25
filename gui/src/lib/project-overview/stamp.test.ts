import { expect, it } from "vitest";
import { makeProjectHome } from "../../test/projectSurfaceFixtures";
import { projectSignalsStamp, projectMapStamp } from "./stamp";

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

it("ignores note text and its context, but rereads a changed folder policy", () => {
  const home = makeProjectHome();
  const before = projectSignalsStamp(home);
  const map = projectMapStamp(home);
  home.notes = [];
  home.contextPreview = "edited";
  expect(projectSignalsStamp(home)).toEqual(before);
  home.settings.body.ignoredPaths = ["generated"];
  expect(projectMapStamp(home)).not.toEqual(map);
});
