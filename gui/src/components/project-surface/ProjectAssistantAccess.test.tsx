import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import {
  defaultProjectEnvironment,
  ProjectEnvironment,
} from "../../lib/projectEnvironment";
import type { WorkspaceConfig } from "../../lib/workbench/harnessTypes";
import type { WritingKind, WritingSample } from "../../lib/researcherClient";
import ProjectAssistantAccess, {
  FIELD_CONVENTIONS_MAX_BYTES,
} from "./ProjectAssistantAccess";

afterEach(cleanup);

const config = (
  workspaceId: string | null,
  body: Record<string, unknown>,
  revision = 1,
): WorkspaceConfig => ({
  scopeKey: workspaceId ?? "global",
  workspaceId,
  schemaVersion: 1,
  body,
  revision,
  updatedAt: "now",
});

const sample = (kind: WritingKind, useAsExample = true): WritingSample => ({
  id: kind,
  title: kind,
  year: 2025,
  kind,
  fileName: `${kind}.pdf`,
  extension: "pdf",
  contentHash: kind,
  words: 1000,
  useAsExample,
  addedAt: "now",
});

function mount(
  project: Record<string, unknown>,
  global: Record<string, unknown>,
  {
    samples = [],
    retiredGrant = false,
  }: { samples?: WritingSample[]; retiredGrant?: boolean } = {},
) {
  const harnessClient = {
    getWorkspaceConfig: vi.fn(async (id: string | null) =>
      id ? config(id, project, 4) : config(null, global),
    ),
    saveWorkspaceConfig: vi.fn(async ({ workspaceId, body }) =>
      config(workspaceId, body, 5),
    ),
  };
  const researcherClient = {
    profile: vi.fn(async () => ({
      about: "",
      style: "",
      samples,
      folder: "",
      maxNoteBytes: 0,
      maxSamples: 0,
    })),
  };
  const reportError = vi.fn();
  render(
    <ProjectEnvironment.Provider
      value={{ ...defaultProjectEnvironment, harnessClient, researcherClient }}
    >
      <ProjectAssistantAccess
        workspaceId="ws"
        reportError={reportError}
        retiredGrant={retiredGrant}
      />
    </ProjectEnvironment.Provider>,
  );
  return { harnessClient, researcherClient, reportError };
}

it("shows the inherited access until the project chooses its own", async () => {
  const { harnessClient } = mount({ webSearch: true }, {});
  const readOnly = screen.getByRole("radio", { name: /^No/ });
  await waitFor(() => expect(readOnly).toBeEnabled());
  expect(readOnly).toBeChecked();
  expect(
    screen.getByText(
      "Applies from the next message, unless a conversation sets its own access.",
    ),
  ).toBeVisible();
  fireEvent.click(screen.getByRole("radio", { name: /^Yes/ }));
  await waitFor(() =>
    expect(harnessClient.saveWorkspaceConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        workspaceId: "ws",
        expectedRevision: 4,
        body: { webSearch: true, mode: "edit" },
      }),
    ),
  );
  expect(await screen.findByRole("radio", { name: /^Yes/ })).toBeChecked();
  expect(screen.getByRole("note")).toHaveTextContent(
    "Back up this folder before allowing edits",
  );
});

it("shows the project’s own choice over the global default", async () => {
  mount({ mode: "edit" }, { mode: "inspect" });
  expect(await screen.findByRole("note")).toHaveTextContent(
    "Back up this folder before allowing edits",
  );
  expect(screen.getByRole("radio", { name: /^Yes/ })).toBeChecked();
});

const conventionsField = () =>
  screen.getByRole("textbox", { name: "Field and conventions" });
const saveConventions = () =>
  screen.getByRole("button", { name: "Save field and conventions" });

it("saves the field and conventions with the project’s other settings", async () => {
  const { harnessClient } = mount(
    { mode: "edit", fieldConventions: "Economics." },
    {},
  );
  await waitFor(() => expect(conventionsField()).toHaveValue("Economics."));
  expect(conventionsField()).toHaveAccessibleDescription(
    "Applies from the next message.",
  );
  expect(saveConventions()).toBeDisabled();
  fireEvent.change(conventionsField(), {
    target: {
      value: "  Economics. Cluster standard errors as in the paper.\n",
    },
  });
  fireEvent.click(saveConventions());
  await waitFor(() =>
    expect(harnessClient.saveWorkspaceConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        workspaceId: "ws",
        expectedRevision: 4,
        body: {
          mode: "edit",
          fieldConventions:
            "Economics. Cluster standard errors as in the paper.",
        },
      }),
    ),
  );
  await waitFor(() => expect(saveConventions()).toBeDisabled());
  expect(screen.getByRole("radio", { name: /^Yes/ })).toBeChecked();
});

it("removes the field and conventions when cleared", async () => {
  const { harnessClient } = mount(
    { webSearch: true, fieldConventions: "Economics." },
    {},
  );
  await waitFor(() => expect(conventionsField()).toHaveValue("Economics."));
  fireEvent.change(conventionsField(), { target: { value: " \n " } });
  fireEvent.click(saveConventions());
  await waitFor(() =>
    expect(harnessClient.saveWorkspaceConfig).toHaveBeenCalledWith(
      expect.objectContaining({ body: { webSearch: true } }),
    ),
  );
});

it("keeps the field and conventions within 4 KiB of text", async () => {
  const { harnessClient } = mount({}, {});
  await waitFor(() => expect(conventionsField()).toBeEnabled());
  // Two bytes each: within the character count, over the byte limit.
  fireEvent.change(conventionsField(), {
    target: { value: "é".repeat(FIELD_CONVENTIONS_MAX_BYTES / 2 + 1) },
  });
  expect(screen.getByRole("alert")).toHaveTextContent("4 KiB");
  expect(conventionsField()).toHaveAttribute("aria-invalid", "true");
  expect(saveConventions()).toBeDisabled();
  fireEvent.change(conventionsField(), {
    target: { value: "é".repeat(FIELD_CONVENTIONS_MAX_BYTES / 2) },
  });
  expect(screen.queryByRole("alert")).toBeNull();
  expect(saveConventions()).toBeEnabled();
  fireEvent.click(saveConventions());
  await waitFor(() =>
    expect(harnessClient.saveWorkspaceConfig).toHaveBeenCalledTimes(1),
  );
});

const aboutYou = () =>
  screen.getByRole("switch", { name: /^Use About you in this project/ });

it("uses About you unless the project turns it off", async () => {
  const { harnessClient } = mount({ mode: "edit" }, {});
  await waitFor(() => expect(aboutYou()).toBeEnabled());
  expect(aboutYou()).toBeChecked();
  expect(aboutYou()).toHaveAccessibleDescription(/Settings → About you/);
  fireEvent.click(aboutYou());
  await waitFor(() =>
    expect(harnessClient.saveWorkspaceConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        workspaceId: "ws",
        expectedRevision: 4,
        body: { mode: "edit", aboutYou: false },
      }),
    ),
  );
  await waitFor(() => expect(aboutYou()).not.toBeChecked());
});

it("turning About you back on leaves the project with no setting of its own", async () => {
  const { harnessClient } = mount({ mode: "edit", aboutYou: false }, {});
  await waitFor(() => expect(aboutYou()).not.toBeChecked());
  fireEvent.click(aboutYou());
  await waitFor(() =>
    expect(harnessClient.saveWorkspaceConfig).toHaveBeenCalledWith(
      expect.objectContaining({ body: { mode: "edit" } }),
    ),
  );
  await waitFor(() => expect(aboutYou()).toBeChecked());
});

const startWith = () => screen.queryByRole("group", { name: "Start with" });
const proposals = () => screen.getByRole("radio", { name: "Grant proposals" });
const papers = () => screen.getByRole("radio", { name: "Papers" });

it("offers grant proposals first once About you has one as an example", async () => {
  const { harnessClient } = mount(
    { mode: "edit" },
    {},
    {
      samples: [sample("paper"), sample("grant")],
    },
  );
  await waitFor(() => expect(startWith()).toBeEnabled());
  expect(papers()).toBeChecked();
  fireEvent.click(proposals());
  await waitFor(() =>
    expect(harnessClient.saveWorkspaceConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        workspaceId: "ws",
        expectedRevision: 4,
        body: { mode: "edit", writingExamples: "grant" },
      }),
    ),
  );
  await waitFor(() => expect(proposals()).toBeChecked());
});

it("has nothing to choose without a grant proposal used as an example", async () => {
  const { researcherClient } = mount(
    {},
    {},
    {
      samples: [sample("paper"), sample("grant", false)],
    },
  );
  await waitFor(() => expect(aboutYou()).toBeEnabled());
  await waitFor(() => expect(researcherClient.profile).toHaveBeenCalled());
  expect(startWith()).toBeNull();
});

it("keeps a retired grant Kind until the project chooses papers", async () => {
  const { harnessClient } = mount({}, {}, { retiredGrant: true });
  await waitFor(() => expect(startWith()).toBeEnabled());
  expect(proposals()).toBeChecked();
  fireEvent.click(papers());
  await waitFor(() =>
    expect(harnessClient.saveWorkspaceConfig).toHaveBeenCalledWith(
      expect.objectContaining({ body: { writingExamples: "paper" } }),
    ),
  );
});

it("hides the choice while the project leaves About you out", async () => {
  mount(
    { aboutYou: false, writingExamples: "grant" },
    {},
    {
      samples: [sample("grant")],
    },
  );
  await waitFor(() => expect(aboutYou()).not.toBeChecked());
  expect(startWith()).toBeNull();
});
