import { afterEach, expect, it, vi } from "vitest";
import { fileDraftKey, projectFileScope } from "../../lib/sharedFileDrafts";
import { saveRetainedManuscriptDrafts } from "./manuscriptDrafts";

const mocks = vi.hoisted(() => ({ mutate: vi.fn() }));
vi.mock("../../lib/studioClient", () => ({
  studioClient: { mutate: mocks.mutate },
}));

afterEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
});

it("reports a corrupt retained draft as unreadable before saving anything", async () => {
  const scope = projectFileScope("ws", "");
  localStorage.setItem(fileDraftKey(scope, "chapter.tex"), "{not json");
  await expect(
    saveRetainedManuscriptDrafts("ws", "", "main.tex"),
  ).rejects.toThrow(
    "Couldn't read a saved draft. Open that file before building.",
  );
  expect(mocks.mutate).not.toHaveBeenCalled();
});
