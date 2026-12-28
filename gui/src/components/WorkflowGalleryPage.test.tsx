import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import WorkflowGalleryPage from "./WorkflowGalleryPage";
import { requestedDesign } from "./pipeline-editor/designRequest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const navigate = vi.hoisted(() => vi.fn(async () => true));
vi.mock("../lib/router", () => ({ router: { navigate } }));

describe("WorkflowGalleryPage", () => {
  beforeEach(() => {
    invoke.mockReset();
    navigate.mockClear();
    invoke.mockImplementation(
      (command: string, args?: Record<string, unknown>) => {
        if (command === "list_profiles") return Promise.resolve([]);
        if (command === "create_profile") {
          return Promise.resolve({
            id: "revision-response-check",
            name: args?.name,
            step_count: 2,
            builtin: false,
          });
        }
        if (command === "get_orientation_defaults") {
          return Promise.resolve({
            schema: { type: "object", required: ["metadata"] },
          });
        }
        if (command === "save_pipeline_config") return Promise.resolve();
        if (command === "switch_profile")
          return Promise.resolve(
            (
              invoke.mock.calls.find(
                ([name]) => name === "save_pipeline_config",
              )?.[1] as { config: unknown }
            ).config,
          );
        return Promise.reject(new Error(`unexpected command: ${command}`));
      },
    );
  });

  it("titles the page and filters by category", async () => {
    const user = userEvent.setup();
    render(<WorkflowGalleryPage onInstalled={vi.fn()} />);

    expect(
      screen.getByRole("heading", { level: 1, name: "Workflow gallery" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Teaching" }));
    expect(screen.getByRole("button", { name: "Teaching" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(
      screen.queryByRole("heading", { name: "Revision Response Check" }),
    ).not.toBeInTheDocument();
  });

  it("adds a gallery item as an editable workflow without changing New review's", async () => {
    const user = userEvent.setup();
    const onInstalled = vi.fn();
    render(<WorkflowGalleryPage onInstalled={onInstalled} />);

    const card = (
      await screen.findByRole("heading", { name: "Revision Response Check" })
    ).closest("article")!;
    expect(card).not.toHaveTextContent(/\d+ steps/);
    const add = within(card).getByRole("button", { name: "Add workflow" });
    expect(add).not.toHaveClass("ui-button--primary");
    await user.click(add);

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_pipeline_config", {
        profileId: "revision-response-check",
        config: expect.objectContaining({
          steps: expect.any(Array),
          orientation_schema: { type: "object", required: ["metadata"] },
        }),
      }),
    );
    const notice = await screen.findByRole("status");
    expect(
      within(card).queryByRole("button", { name: "Add workflow" }),
    ).toBeNull();
    expect(notice).toHaveTextContent(
      "Added “Revision Response Check” to your workflows.",
    );
    expect(invoke).not.toHaveBeenCalledWith(
      "switch_profile",
      expect.anything(),
    );
    expect(onInstalled).not.toHaveBeenCalled();

    await user.click(
      within(card).getByRole("button", { name: "Use for a new review" }),
    );
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("switch_profile", {
        id: "revision-response-check",
      }),
    );
    expect(onInstalled).toHaveBeenCalledWith(
      expect.objectContaining({ steps: expect.any(Array) }),
    );
    expect(navigate).toHaveBeenCalledWith({ page: "main" });
  });

  it("opens an added workflow in the designer without making it New review's", async () => {
    const user = userEvent.setup();
    render(<WorkflowGalleryPage onInstalled={vi.fn()} />);
    const card = (
      await screen.findByRole("heading", { name: "Revision Response Check" })
    ).closest("article")!;
    await user.click(
      within(card).getByRole("button", { name: "Add workflow" }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Open in designer" }),
    );
    expect(navigate).toHaveBeenCalledWith({ page: "pipeline" });
    expect(requestedDesign()).toBe("revision-response-check");
    expect(invoke).not.toHaveBeenCalledWith(
      "switch_profile",
      expect.anything(),
    );
  });

  it("avoids an existing profile id even when its display name differs", async () => {
    invoke.mockImplementation(
      (command: string, args?: Record<string, unknown>) => {
        if (command === "list_profiles") {
          return Promise.resolve([
            {
              id: "revision-response-check",
              name: "A differently named profile",
              step_count: 1,
              builtin: false,
            },
          ]);
        }
        if (command === "create_profile") {
          return Promise.resolve({
            id: "revision-response-check-2",
            name: args?.name,
            step_count: 2,
            builtin: false,
          });
        }
        if (command === "get_orientation_defaults") {
          return Promise.resolve({
            schema: { type: "object", required: ["metadata"] },
          });
        }
        if (command === "save_pipeline_config") return Promise.resolve();
        if (command === "switch_profile") return Promise.resolve({ steps: [] });
        return Promise.reject(new Error(`unexpected command: ${command}`));
      },
    );
    const user = userEvent.setup();
    render(<WorkflowGalleryPage onInstalled={() => {}} />);

    const card = (
      await screen.findByRole("heading", { name: "Revision Response Check" })
    ).closest("article")!;
    await user.click(card.querySelector("button")!);

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("create_profile", {
        name: "Revision Response Check (2)",
      }),
    );
  });
});
