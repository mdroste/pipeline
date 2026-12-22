import { describe, it, expect, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import type { PipelineConfig, ProfileSummary } from "../lib/workflowTypes";
import {
  invoke,
  notify,
  makeConfig,
  resetPipelinePageMocks,
} from "./PipelinePage.test-support";
import PipelinePage from "./PipelinePage";

const builtins: ProfileSummary[] = [
  {
    id: "auto-paper-review",
    name: "Paper Review",
    step_count: 2,
    builtin: true,
  },
  { id: "mine", name: "My Paper Review", step_count: 2, builtin: false },
];

/** Paper Review open, with duplicate/save/switch answering like the backend. */
function mockBuiltin(extra: Record<string, (args: never) => unknown> = {}) {
  let copy: PipelineConfig | null = null;
  invoke.mockImplementation((cmd: string, args: Record<string, unknown>) => {
    if (cmd in extra)
      return Promise.resolve().then(() => extra[cmd](args as never));
    if (cmd === "get_pipeline_config") return Promise.resolve(makeConfig());
    if (cmd === "list_profiles") return Promise.resolve(builtins);
    if (cmd === "get_active_profile")
      return Promise.resolve("auto-paper-review");
    if (cmd === "duplicate_profile")
      return Promise.resolve({
        id: "my-paper-review-2",
        name: args.newName,
        step_count: 2,
        builtin: false,
      });
    if (cmd === "save_pipeline_config") {
      if (args.profileId === "auto-paper-review")
        return Promise.reject(new Error("built-in"));
      copy = args.config as PipelineConfig;
      return Promise.resolve();
    }
    if (cmd === "switch_profile" || cmd === "get_profile_config")
      return Promise.resolve(copy ?? makeConfig());
    if (cmd === "get_settings") return Promise.reject(new Error("not needed"));
    return Promise.reject(new Error(`unexpected command: ${cmd}`));
  });
}

describe("PipelinePage built-in workflows", () => {
  beforeEach(resetPipelinePageMocks);

  it("marks a built-in read-only and offers a copy instead of edits to it", async () => {
    const user = userEvent.setup();
    mockBuiltin();
    render(<PipelinePage onClose={() => {}} />);

    const note = await screen.findByRole("note");
    expect(note).toHaveTextContent("Paper Review is built in, so it stays");
    expect(
      screen.getByRole("combobox", { name: "Workflow" }),
    ).toHaveTextContent("Built-in");
    expect(
      screen.getByRole("button", { name: "Duplicate to edit" }),
    ).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();

    await user.click(
      screen.getByRole("button", { name: "More workflow actions" }),
    );
    expect(
      screen.getByRole("menuitem", { name: "Duplicate to edit…" }),
    ).toBeEnabled();
    for (const name of [/Rename/, /Delete/, /Reset/])
      expect(screen.queryByRole("menuitem", { name })).toBeNull();
  });

  it("saves edits to a built-in as a new workflow and opens it", async () => {
    const user = userEvent.setup();
    mockBuiltin();
    render(<PipelinePage onClose={() => {}} />);
    await user.click((await screen.findAllByText("Technical"))[0]);
    await user.type(await screen.findByLabelText("Step label"), "!");

    // Cmd+S on a built-in asks for the copy's name rather than saving.
    fireEvent.keyDown(window, { key: "s", metaKey: true });
    const dialog = await screen.findByRole("dialog", {
      name: "Save as a new workflow",
    });
    expect(dialog).toHaveTextContent("Paper Review is built in");
    const name = screen.getByRole("textbox", { name: "Name" });
    // "My Paper Review" is taken, so the next free name is suggested.
    expect(name).toHaveValue("My Paper Review (2)");

    await user.clear(name);
    await user.type(name, "my paper review");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "A workflow named “My Paper Review” already exists.",
    );
    expect(screen.getByRole("button", { name: "Save copy" })).toBeDisabled();

    await user.clear(name);
    await user.type(name, "Referee 2 checks{Enter}");

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("get_profile_config", {
        id: "my-paper-review-2",
      }),
    );
    expect(
      invoke.mock.calls.some(([command]) => command === "switch_profile"),
    ).toBe(false);
    expect(invoke).toHaveBeenCalledWith("duplicate_profile", {
      sourceId: "auto-paper-review",
      newName: "Referee 2 checks",
    });
    const save = invoke.mock.calls.find(
      ([command]) => command === "save_pipeline_config",
    );
    expect(save?.[1].profileId).toBe("my-paper-review-2");
    expect(save?.[1].config.steps[0].label).toBe("Technical!");
    expect(notify).toHaveBeenCalledWith(
      "Saved as “Referee 2 checks”. Paper Review is unchanged.",
      "success",
    );
  });

  it("removes a copy whose edits could not be saved", async () => {
    const user = userEvent.setup();
    mockBuiltin({
      save_pipeline_config: () => {
        throw new Error("Step label is too long");
      },
      delete_profile: () => undefined,
    });
    render(<PipelinePage onClose={() => {}} />);
    await user.click((await screen.findAllByText("Technical"))[0]);
    await user.type(await screen.findByLabelText("Step label"), "!");
    await user.click(
      screen.getByRole("button", { name: "Save as new workflow…" }),
    );
    await user.click(screen.getByRole("button", { name: "Save copy" }));

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("delete_profile", {
        id: "my-paper-review-2",
      }),
    );
    expect(notify).toHaveBeenCalledWith(
      expect.stringContaining("Couldn’t save the copy"),
    );
    expect(
      invoke.mock.calls.some(([command]) => command === "switch_profile"),
    ).toBe(false);
  });
});
