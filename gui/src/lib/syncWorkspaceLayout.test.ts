import { beforeEach, describe, expect, it } from "vitest";
import {
  captureSyncLayout,
  hasSyncLayoutBackup,
  restoreSyncLayout,
  undoSyncLayout,
  validateSyncLayout,
} from "./syncWorkspaceLayout";

describe("portable workspace layout", () => {
  beforeEach(() => localStorage.clear());

  it("carries navigation and file tabs, excluding credentials, buffers and provider settings", () => {
    localStorage.setItem("pipeline.workspace.workspaceId", "study");
    localStorage.setItem(
      "pipeline.files.layout.study",
      '{"active":"analysis.py"}',
    );
    localStorage.setItem("pipeline.files.draft.study", "unwritten code");
    localStorage.setItem("openai_api_key", "private");
    localStorage.setItem("pipeline.settings", '{"mode":"edit"}');
    expect(captureSyncLayout()).toEqual({
      "pipeline.workspace.workspaceId": "study",
      "pipeline.files.layout.study": '{"active":"analysis.py"}',
    });
  });

  it("resumes and undoes without changing local buffers or credentials", () => {
    localStorage.setItem("pipeline.workspace.workspaceId", "local");
    localStorage.setItem("pipeline.workspace.sessionId", "local-chat");
    localStorage.setItem("pipeline.files.draft.local", "unsaved");
    localStorage.setItem("openai_api_key", "secret");
    restoreSyncLayout({ "pipeline.workspace.workspaceId": "remote" });
    expect(captureSyncLayout()).toEqual({
      "pipeline.workspace.workspaceId": "remote",
    });
    expect(hasSyncLayoutBackup()).toBe(true);
    expect(localStorage.getItem("pipeline.files.draft.local")).toBe("unsaved");
    expect(localStorage.getItem("openai_api_key")).toBe("secret");
    undoSyncLayout();
    expect(captureSyncLayout()).toEqual({
      "pipeline.workspace.workspaceId": "local",
      "pipeline.workspace.sessionId": "local-chat",
    });
    expect(hasSyncLayoutBackup()).toBe(false);
  });

  it("rejects foreign preferences and oversized Unicode before changing storage", () => {
    localStorage.setItem("pipeline.workspace.workspaceId", "local");
    expect(() => restoreSyncLayout({ openai_api_key: "incoming" })).toThrow(
      "unsupported",
    );
    expect(() =>
      validateSyncLayout({ "pipeline.desk.study": "界".repeat(22_000) }),
    ).toThrow("too large");
    expect(captureSyncLayout()).toEqual({
      "pipeline.workspace.workspaceId": "local",
    });
    expect(hasSyncLayoutBackup()).toBe(false);
  });

  it("rolls back if a storage write fails midway through restoring", () => {
    localStorage.setItem("pipeline.workspace.workspaceId", "local");
    localStorage.setItem("pipeline.workspace.sessionId", "chat");
    const failingStorage: Storage = {
      get length() {
        return localStorage.length;
      },
      key: (index) => localStorage.key(index),
      getItem: (key) => localStorage.getItem(key),
      removeItem: (key) => localStorage.removeItem(key),
      clear: () => localStorage.clear(),
      setItem: (key, value) => {
        if (value === "remote") throw new Error("Storage full");
        localStorage.setItem(key, value);
      },
    };
    expect(() =>
      restoreSyncLayout(
        { "pipeline.workspace.workspaceId": "remote" },
        failingStorage,
      ),
    ).toThrow("Storage full");
    expect(captureSyncLayout()).toEqual({
      "pipeline.workspace.workspaceId": "local",
      "pipeline.workspace.sessionId": "chat",
    });
  });
});
