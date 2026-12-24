import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  confirmQuit,
  confirmUpdateRestart,
  restartWarning,
} from "./updateRestart";

const invoke = vi.hoisted(() => vi.fn());
const confirmDialog = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../components/DialogService", () => ({ confirmDialog }));

const idle = {
  unsavedChanges: false,
  reviews: false,
  conversations: false,
  automations: false,
};

describe("restartWarning", () => {
  it("stays quiet when nothing would be lost", () => {
    expect(restartWarning(idle)).toBeNull();
  });

  it("names what a restart would interrupt", () => {
    expect(restartWarning({ ...idle, unsavedChanges: true })).toBe(
      "Restarting will discard your unsaved changes.",
    );
    expect(restartWarning({ ...idle, reviews: true })).toBe(
      "Restarting will stop running reviews.",
    );
    expect(
      restartWarning({
        unsavedChanges: true,
        reviews: true,
        conversations: true,
        automations: true,
      }),
    ).toBe(
      "Restarting will discard your unsaved changes and stop running reviews, conversations and automations.",
    );
  });
});

describe("quitting", () => {
  it("counts the reviews that are waiting", () => {
    expect(
      restartWarning({ ...idle, reviews: true, waitingReviews: 2 }, "Quitting"),
    ).toBe(
      "Quitting will stop running reviews. 2 reviews are waiting to run and won’t start.",
    );
    expect(restartWarning({ ...idle, waitingReviews: 1 }, "Quitting")).toBe(
      "1 review is waiting to run and won’t start.",
    );
  });

  it("names a review that is still being set up", () => {
    expect(
      restartWarning(
        { ...idle, unsavedChanges: true, reviewDraft: true, reviews: true },
        "Quitting",
      ),
    ).toBe(
      "Quitting will discard your unsaved changes, discard the review you’re setting up and stop running reviews.",
    );
  });

  it("does not ask when nothing would be lost", async () => {
    invoke.mockReset().mockResolvedValue(0);
    confirmDialog.mockReset();
    await expect(confirmQuit(idle, confirmDialog)).resolves.toBe(true);
    expect(confirmDialog).not.toHaveBeenCalled();
  });
});

describe("confirmUpdateRestart", () => {
  const work = { unsavedChanges: false, reviews: false, conversations: false };

  beforeEach(() => {
    invoke.mockReset();
    confirmDialog.mockReset();
  });

  it("restarts without asking when nothing is running", async () => {
    invoke.mockResolvedValue(0);
    await expect(confirmUpdateRestart(work, confirmDialog)).resolves.toBe(true);
    expect(confirmDialog).not.toHaveBeenCalled();
  });

  it("lets the researcher defer restarting for a standalone local job", async () => {
    invoke.mockImplementation(async (name) =>
      name === "update_has_local_jobs" ? true : 0,
    );
    confirmDialog.mockResolvedValue(false);
    await expect(confirmUpdateRestart(work, confirmDialog)).resolves.toBe(
      false,
    );
    expect(confirmDialog).toHaveBeenCalledWith(
      "Restarting will stop running local jobs.",
      expect.anything(),
    );
  });

  it("asks when an automation is running", async () => {
    invoke.mockResolvedValue(2);
    confirmDialog.mockResolvedValue(false);
    await expect(confirmUpdateRestart(work, confirmDialog)).resolves.toBe(
      false,
    );
    expect(confirmDialog).toHaveBeenCalledWith(
      "Restarting will stop running automations.",
      expect.objectContaining({ confirmLabel: "Restart now" }),
    );
  });

  it("still warns about known work if automations cannot be read", async () => {
    invoke.mockRejectedValue(new Error("unavailable"));
    confirmDialog.mockResolvedValue(true);
    await confirmUpdateRestart({ ...work, reviews: true }, confirmDialog);
    expect(confirmDialog).toHaveBeenCalledWith(
      "Restarting will stop running reviews.",
      expect.anything(),
    );
  });
});
