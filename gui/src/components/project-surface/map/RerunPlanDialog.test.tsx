import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import { projectMapFixture } from "../../../../e2e/projectMapFixture";
import type { ProjectMap } from "../../../lib/project-map/types";
import RerunPlanDialog from "./RerunPlanDialog";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

/** Three exhibits behind, brought up to date by two scripts in turn. */
function behindMap(): ProjectMap {
  const { map } = projectMapFixture();
  // The panel was built before the figure fell behind it, so it is not rerun.
  return {
    ...map,
    scripts: map.scripts.map((script) =>
      script.path === "code/01_build_panel.do"
        ? { ...script, changedMs: 0 }
        : script,
    ),
  };
}

/** The same project once nothing is behind its code or data. */
function currentMap(map: ProjectMap): ProjectMap {
  return {
    ...map,
    exhibits: map.exhibits.map((exhibit) => ({
      ...exhibit,
      state: {
        ...exhibit.state,
        state: "current",
        because: null,
        becauseMs: null,
      },
    })),
  };
}

const runs: { id: string; profileId: string; outcome: string }[] = [];
/** Runs that have started but not yet returned, when `holdRuns` is set. */
const held: (() => void)[] = [];
let holdRuns = false;
beforeEach(() => {
  runs.length = 0;
  held.length = 0;
  holdRuns = false;
  const scripts = projectMapFixture().map.scripts;
  invoke.mockReset();
  invoke.mockImplementation(
    async (command: string, args: Record<string, unknown>) => {
      if (command === "workbench_list_execution_profiles")
        return scripts.map((script) => ({
          id: `p:${script.path}`,
          name: script.path,
          entrypoint: script.path,
          inputs: [script.path],
          testStatus: "passed",
          timeoutSeconds: 600,
        }));
      if (command === "workbench_list_executions") return runs;
      if (command === "workbench_preview_host_execution")
        return {
          profileId: args.profileId,
          fingerprint: `f:${String(args.profileId)}`,
          command: ["run", String(args.profileId).slice(2)],
          cwd: ".",
          authorized: true,
        };
      if (command === "workbench_run_execution") {
        const request = args.request as { profileId: string };
        const run = {
          id: `run${runs.length + 1}`,
          profileId: request.profileId,
          outcome: "completed",
        };
        runs.push(run);
        if (holdRuns) await new Promise<void>((done) => held.push(done));
        return run;
      }
      return [];
    },
  );
});

/**
 * Stands in for the exhibits page: like its `reload`, `onFinished` hands the
 * dialog a new map object, read again after the run.
 */
function Page({
  first,
  reread,
}: {
  first: ProjectMap;
  reread: (map: ProjectMap) => ProjectMap;
}) {
  const [map, setMap] = useState(first);
  const [open, setOpen] = useState(true);
  return (
    <>
      <button type="button" onClick={() => setOpen(true)}>
        Bring up to date
      </button>
      <RerunPlanDialog
        workspaceId="w1"
        map={map}
        open={open}
        onClose={() => setOpen(false)}
        onOpenFile={vi.fn()}
        onFinished={() => setMap(reread)}
      />
    </>
  );
}

const ran = () =>
  invoke.mock.calls
    .filter(([command]) => command === "workbench_run_execution")
    .map(
      ([, args]) =>
        (args as { request: { profileId: string } }).request.profileId,
    );

/** Let any reading the last render started arrive. */
const settle = () =>
  act(async () => {
    await new Promise((done) => setTimeout(done, 0));
  });

it("stops a two-script plan after the script that is running", async () => {
  holdRuns = true;
  render(<Page first={behindMap()} reread={(map) => ({ ...map })} />);
  const dialog = await screen.findByRole("dialog", {
    name: "Bring 3 tables and figures up to date",
  });
  fireEvent.click(
    await within(dialog).findByRole("button", { name: "Run 2 scripts" }),
  );
  const stop = await within(dialog).findByRole("button", {
    name: "Stop after this script",
  });
  expect(stop).toBeEnabled();
  // Nothing else in the plan can be pressed while it runs.
  expect(within(dialog).queryByRole("button", { name: /^Run / })).toBeNull();
  expect(
    within(dialog).getByRole("button", { name: "code/05_event_study.R" }),
  ).toBeDisabled();
  expect(
    within(dialog).getByRole("button", { name: "Close panel" }),
  ).toBeEnabled();

  fireEvent.click(stop);
  await act(async () => held.shift()!());
  await within(dialog).findByRole("button", { name: "Close" });
  expect(ran()).toEqual(["p:code/05_event_study.R"]);
  const steps = within(dialog).getAllByRole("listitem");
  expect(steps.map((step) => step.textContent)).toEqual([
    expect.stringContaining("Finished"),
    expect.stringContaining("Not run"),
  ]);
});

it("keeps each script's result when the map is read again after the run", async () => {
  render(<Page first={behindMap()} reread={currentMap} />);
  const dialog = await screen.findByRole("dialog", {
    name: "Bring 3 tables and figures up to date",
  });
  fireEvent.click(
    await within(dialog).findByRole("button", { name: "Run 2 scripts" }),
  );
  await within(dialog).findByRole("button", { name: "Close" });
  await settle();
  expect(ran()).toEqual([
    "p:code/05_event_study.R",
    "p:code/06_leave_one_out.do",
  ]);
  expect(within(dialog).getAllByText("Finished")).toHaveLength(2);
  expect(within(dialog).queryByText("Reading what would run…")).toBeNull();
  expect(dialog).toHaveAccessibleName("Bring 3 tables and figures up to date");

  // Opening it again reads the plan afresh, from the map read after the run.
  fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
  fireEvent.click(screen.getByRole("button", { name: "Bring up to date" }));
  const again = await screen.findByRole("dialog");
  expect(
    await within(again).findByText(
      "Every table and figure is up to date with its code and data.",
    ),
  ).toBeVisible();
  expect(within(again).queryByText("Finished")).toBeNull();
});

it("says when there is nothing to run instead of reading forever", async () => {
  render(<Page first={currentMap(behindMap())} reread={(map) => map} />);
  const dialog = await screen.findByRole("dialog");
  expect(
    await within(dialog).findByText(
      "Every table and figure is up to date with its code and data.",
    ),
  ).toBeVisible();
  expect(within(dialog).queryByText("Reading what would run…")).toBeNull();
  expect(within(dialog).queryByRole("listitem")).toBeNull();
});

const changed =
  "Its command or files changed after you reviewed this plan. Close it and open it again to review them.";
/** The second script reads a file the first one writes, which is not there
 * until then. `refuse` stands for a change the plan did not make. */
function linked(refuse = false) {
  const first = "code/05_event_study.R";
  const second = "code/06_leave_one_out.do";
  const original = invoke.getMockImplementation()!;
  const profile = (script: string, more: Record<string, unknown>) => ({
    id: `p:${script}`,
    name: script,
    entrypoint: script,
    argv: ["run", script],
    outputs: [],
    testStatus: "passed",
    revision: 1,
    timeoutSeconds: 600,
    ...more,
  });
  const inputs = {
    files: [
      { path: second, contentHash: "script" },
      { path: "data/clean.dta", missing: true },
    ],
  };
  invoke.mockImplementation(
    async (command: string, args: Record<string, unknown>) => {
      if (command === "workbench_list_execution_profiles")
        return [
          profile(first, { inputs: [first], outputs: ["data/clean.dta"] }),
          profile(second, { inputs: [second, "data/clean.dta"] }),
        ];
      if (
        command === "workbench_preview_host_execution" &&
        args.profileId === `p:${second}`
      )
        return {
          profileId: args.profileId,
          fingerprint: "reviewed",
          command: ["run", second],
          cwd: ".",
          outputs: [],
          inputs,
          authorized: false,
        };
      if (command === "workbench_authorize_planned_execution") {
        const { profileId } = args.request as { profileId: string };
        if (refuse && profileId === `p:${second}`)
          throw { code: "conflict", message: changed, retryable: false };
        return { profileId, authorized: true };
      }
      return original(command, args);
    },
  );
  return { first, second, inputs };
}
const runPlan = async () => {
  render(<Page first={behindMap()} reread={(map) => map} />);
  fireEvent.click(
    await screen.findByRole("button", { name: "Authorize and run 2 scripts" }),
  );
  await screen.findByRole("button", { name: "Close" });
};

it("goes on when an earlier script wrote the next one's input", async () => {
  const { first, second, inputs } = linked();
  await runPlan();
  expect(ran()).toEqual([`p:${first}`, `p:${second}`]);
  expect(invoke).toHaveBeenCalledWith("workbench_preview_host_execution", {
    profileId: `p:${second}`,
    writtenFirst: ["data/clean.dta"],
  });
  // What was reviewed goes back, with the run that may have changed an input.
  expect(invoke).toHaveBeenCalledWith("workbench_authorize_planned_execution", {
    request: {
      profileId: `p:${second}`,
      fingerprint: "reviewed",
      inputs,
      writtenFirst: [{ path: "data/clean.dta", writtenBy: ["run1"] }],
    },
  });
});

it("stops at a script that changed after the plan was reviewed", async () => {
  const { first } = linked(true);
  await runPlan();
  expect(ran()).toEqual([`p:${first}`]);
  expect(screen.getByText(new RegExp(changed))).toBeVisible();
});
