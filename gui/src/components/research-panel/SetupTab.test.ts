import { expect, it } from "vitest";
import { accessWords } from "./SetupTab";

it("names access in the words of the Access control under the message box", () => {
  expect(accessWords({ runtime: "codex" }, "inspect")).toBe("Read only");
  expect(accessWords({ runtime: "codex" }, "edit")).toBe("Ask before changes");
  expect(accessWords({ runtime: "codex", approvalMode: "auto" }, "edit")).toBe(
    "Automatic review",
  );
  expect(accessWords({ runtime: "claude" }, "edit")).toBe("Work freely");
  expect(accessWords({ runtime: "codex", mode: "inspect" }, "edit")).toBe(
    "Read only",
  );
});
