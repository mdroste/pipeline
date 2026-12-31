import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import {
  plainErrorText,
  withPlainDetails,
  withPlainReason,
  workbenchErrorMessage,
} from "./workbenchError";

describe("workbenchErrorMessage", () => {
  it("renders structured Tauri command errors with their recovery guidance", () => {
    expect(
      workbenchErrorMessage({
        code: "app_server_unavailable",
        message: "No compatible Codex runtime was found.",
        retryable: false,
        recovery: "Install Codex CLI 0.165.0 or newer and try again.",
      }),
    ).toBe(
      "No compatible Codex runtime was found. Install Codex CLI 0.165.0 or newer and try again.",
    );
  });

  it("renders ordinary JavaScript and string errors", () => {
    expect(workbenchErrorMessage(new Error("The request timed out."))).toBe(
      "The request timed out.",
    );
    expect(workbenchErrorMessage("Connection closed")).toBe(
      "Connection closed",
    );
  });

  it("does not pass on text left behind by coercing an object", () => {
    expect(workbenchErrorMessage("[object Object]")).toBe(
      "Pipeline couldn’t complete this action. If it keeps happening, choose Report a problem in Help.",
    );
    expect(workbenchErrorMessage(new Error("[object Object]"))).toBe(
      "Pipeline couldn’t complete this action. If it keeps happening, choose Report a problem in Help.",
    );
  });

  it("never exposes an object coercion placeholder", () => {
    expect(workbenchErrorMessage({ code: "unknown" })).toBe(
      "Pipeline couldn’t complete this action. If it keeps happening, choose Report a problem in Help.",
    );
  });
});

// Workbench commands reject with objects, and a catch parameter is untyped, so
// the compiler can't see String(e) turn one into "[object Object]".
it("is the one way the interface shows a caught error", () => {
  const root = join(process.cwd(), "src");
  const coerced = readdirSync(root, { recursive: true, encoding: "utf8" })
    .map((file) => file.replaceAll("\\", "/"))
    .filter((file) => /\.tsx?$/.test(file) && !/\.test\.|^test\//.test(file))
    .filter((file) => file !== "lib/workbenchError.ts")
    .flatMap((file) =>
      readFileSync(join(root, file), "utf8")
        .split("\n")
        // Looking for known words in an error is not showing it.
        .filter((line) => !line.includes(".includes("))
        .filter((line) =>
          /\bString\((e|err|error|cause|caught|failure)\)|\.catch\(on[A-Z]\w*\)/.test(
            line,
          ),
        )
        .map((line) => `${file}: ${line.trim()}`),
    );
  expect(coerced).toEqual([]);
});

it("says a deleted project must be restored instead of the storage refusal", () => {
  const plain = "This project is in Trash. Restore it to continue.";
  expect(
    workbenchErrorMessage({
      code: "invalid_input",
      message: "Cannot create a session for an archived workspace",
    }),
  ).toBe(plain);
  expect(
    plainErrorText("Cannot move a conversation into an archived workspace"),
  ).toBe(plain);
  const run = {
    id: "r",
    reason: "Cannot create a session for an archived workspace",
  };
  expect(withPlainReason(run)).toEqual({ id: "r", reason: plain });
  const unchanged = { id: "s", reason: "Task deadline reached" };
  expect(withPlainReason(unchanged)).toBe(unchanged);
  expect(
    withPlainDetails([
      { detail: "Cannot create a session for an archived workspace" },
    ]),
  ).toEqual([{ detail: plain }]);
});
