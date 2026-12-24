import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import type {
  EffectiveHarness,
  HarnessCatalog,
  HarnessModule,
} from "../lib/workbench/harnessTypes";
import WorkspaceAssistantPresetForm from "./WorkspaceAssistantPresetForm";

const module = (
  id: string,
  kind: HarnessModule["kind"],
  name: string,
): HarnessModule => ({
  id,
  kind,
  version: 1,
  name,
  description: name,
  requiresWorkspace: false,
  capability: "read",
  automatic: false,
});

it("keeps Your writing on in a copy of the Writing profile", () => {
  const preset = {
    id: "writing",
    name: "Writing",
    instructions: "Draft.",
    modules: ["paper_context"],
    builtIn: true,
  };
  const onSave = vi.fn();
  render(
    <WorkspaceAssistantPresetForm
      effective={{ preset } as unknown as EffectiveHarness}
      catalog={
        {
          modules: [
            module("paper_context", "context_provider", "Paper context"),
            module("own_writing", "context_provider", "Your writing"),
            module("evidence_inspector", "inspector", "Evidence inspector"),
          ],
          presets: [preset],
          copyModules: { writing: ["paper_context", "own_writing"] },
        } as unknown as HarnessCatalog
      }
      disabled={false}
      onSave={onSave}
    />,
  );
  fireEvent.click(screen.getByText("Create a customized profile"));
  expect(screen.getByRole("checkbox", { name: "Your writing" })).toBeChecked();
  expect(screen.queryByText(/Evidence/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Save as new profile" }));
  expect(onSave).toHaveBeenCalledWith("Writing — custom", "Draft.", [
    "paper_context",
    "own_writing",
  ]);
});
