import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { InputSlot, VarSpec } from "../../lib/workflowTypes";
import { chooseOption, selectValue } from "../../test/selectHelpers";
import {
  MemoizedExtraInputsEditor as ExtraInputsEditor,
  MemoizedVariablesEditor as VariablesEditor,
} from "./ProfileSettingsEditors";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

function Harness({
  onVariables,
  onSlots,
}: {
  onVariables: (variables: VarSpec[]) => void;
  onSlots: (slots: InputSlot[]) => void;
}) {
  const [variables, setVariables] = useState<VarSpec[]>([
    { key: "tone", label: "Tone", kind: "choice", default: "" },
  ]);
  const [slots, setSlots] = useState<InputSlot[]>([
    { key: "rubric", label: "Rubric", mode: "document" },
  ]);
  return (
    <>
      <VariablesEditor
        variables={variables}
        onChange={(next) => {
          setVariables(next);
          onVariables(next);
        }}
      />
      <ExtraInputsEditor
        slots={slots}
        onChange={(next) => {
          setSlots(next);
          onSlots(next);
        }}
      />
    </>
  );
}

describe("comma-separated profile lists", () => {
  it("keeps commas and spaces while typing and commits the parsed list", async () => {
    const user = userEvent.setup();
    const onVariables = vi.fn();
    const onSlots = vi.fn();
    render(<Harness onVariables={onVariables} onSlots={onSlots} />);

    const choices = screen.getByRole("textbox", {
      name: "Variable Tone choices",
    });
    await user.type(choices, "Minor revision, Major revision, ");
    expect(choices).toHaveValue("Minor revision, Major revision, ");
    expect(onVariables).not.toHaveBeenCalled();
    await user.tab();
    expect(onVariables).toHaveBeenLastCalledWith([
      expect.objectContaining({
        choices: ["Minor revision", "Major revision"],
      }),
    ]);
    expect(choices).toHaveValue("Minor revision, Major revision");

    const extensions = screen.getByRole("textbox", {
      name: "Allowed extensions for Rubric",
    });
    await user.type(extensions, ".PDF, docx{Enter}");
    expect(onSlots).toHaveBeenLastCalledWith([
      expect.objectContaining({ extensions: ["pdf", "docx"] }),
    ]);
    expect(extensions).toHaveValue("pdf, docx");
  });
});

describe("input and variable keys", () => {
  it("commits a key on blur and refuses one another input uses", async () => {
    const user = userEvent.setup();
    const onSlots = vi.fn();
    render(<Harness onVariables={vi.fn()} onSlots={onSlots} />);
    await user.click(screen.getByRole("button", { name: "Add input" }));
    expect(onSlots).toHaveBeenLastCalledWith([
      expect.objectContaining({ key: "rubric" }),
      expect.objectContaining({ key: "input1" }),
    ]);
    onSlots.mockClear();

    const key = screen.getByRole("textbox", { name: "Extra input 2 key" });
    await user.clear(key);
    await user.type(key, "rub-ric");
    expect(key).toHaveValue("rubric");
    expect(onSlots).not.toHaveBeenCalled();
    await user.tab();
    expect(onSlots).not.toHaveBeenCalled();
    expect(key).toHaveValue("input1");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "“rubric” is already used.",
    );

    await user.clear(key);
    await user.type(key, "letter{Enter}");
    expect(onSlots).toHaveBeenLastCalledWith([
      expect.objectContaining({ key: "rubric" }),
      expect.objectContaining({ key: "letter" }),
    ]);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("gives a new variable the first unused key", async () => {
    const user = userEvent.setup();
    const onVariables = vi.fn();
    render(<Harness onVariables={onVariables} onSlots={vi.fn()} />);
    const add = screen.getByRole("button", { name: /Add variable/ });
    await user.click(add);
    await user.click(add);
    await user.click(
      screen.getByRole("button", { name: "Remove variable var1" }),
    );
    await user.click(add);
    expect(onVariables).toHaveBeenLastCalledWith([
      expect.objectContaining({ key: "tone" }),
      expect.objectContaining({ key: "var2" }),
      expect.objectContaining({ key: "var1" }),
    ]);
  });
});

describe("profile choice lists", () => {
  it("sets an input's mode and sensitivity and a variable's type", async () => {
    const user = userEvent.setup();
    const onVariables = vi.fn();
    const onSlots = vi.fn();
    render(<Harness onVariables={onVariables} onSlots={onSlots} />);

    const mode = screen.getByRole("combobox", { name: "Extra input 1 mode" });
    expect(selectValue(mode)).toBe("document");
    await chooseOption(user, mode, "folder");
    expect(onSlots).toHaveBeenLastCalledWith([
      expect.objectContaining({ mode: "folder" }),
    ]);
    await chooseOption(
      user,
      screen.getByRole("combobox", { name: "Sensitivity for Rubric" }),
      "confidential",
    );
    expect(onSlots).toHaveBeenLastCalledWith([
      expect.objectContaining({ sensitivity: "confidential" }),
    ]);
    await chooseOption(
      user,
      screen.getByRole("combobox", { name: "Variable 1 type" }),
      "file",
    );
    expect(onVariables).toHaveBeenLastCalledWith([
      expect.objectContaining({ kind: "file" }),
    ]);
  });
});
