import { createRef, useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import Checkbox from "./Checkbox";
import Radio from "./Radio";
import Switch from "./Switch";
import TextField from "./TextField";

describe("Checkbox", () => {
  it("is named by its label and described by its description", () => {
    const change = vi.fn();
    render(
      <Checkbox
        label="Include figures"
        description="Adds every figure to the export."
        checked={false}
        onChange={change}
      />,
    );
    const box = screen.getByRole("checkbox", { name: "Include figures" });
    expect(box).toHaveAccessibleDescription("Adds every figure to the export.");
    fireEvent.click(screen.getByText("Include figures"));
    expect(change).toHaveBeenCalledWith(true, expect.anything());
  });

  it("shows a mixed state and passes the ref and native props through", () => {
    const ref = createRef<HTMLInputElement>();
    render(
      <Checkbox
        ref={ref}
        label="Select all rows"
        hideLabel
        indeterminate
        disabled
        checked={false}
        onChange={() => {}}
      />,
    );
    const box = screen.getByRole("checkbox", { name: "Select all rows" });
    expect(ref.current).toBe(box);
    expect((box as HTMLInputElement).indeterminate).toBe(true);
    expect(box).toBeDisabled();
    expect(screen.getByText("Select all rows").parentElement).toHaveClass(
      "sr-only",
    );
  });
});

describe("Radio", () => {
  it("reports its own value when chosen", () => {
    function Choice() {
      const [value, setValue] = useState<"copy" | "move">("copy");
      return (
        <fieldset>
          <legend>When importing</legend>
          {(["copy", "move"] as const).map((option) => (
            <Radio
              key={option}
              name="mode"
              value={option}
              label={option === "copy" ? "Copy files" : "Move files"}
              description={
                option === "move" ? "Removes the originals." : undefined
              }
              checked={value === option}
              onChange={setValue}
            />
          ))}
        </fieldset>
      );
    }
    render(<Choice />);
    const move = screen.getByRole("radio", { name: "Move files" });
    expect(move).toHaveAccessibleDescription("Removes the originals.");
    fireEvent.click(move);
    expect(move).toBeChecked();
    expect(screen.getByRole("radio", { name: "Copy files" })).not.toBeChecked();
  });
});

describe("Switch", () => {
  it("is a named switch that flips from itself or its label", () => {
    function Setting() {
      const [on, setOn] = useState(false);
      return (
        <Switch
          label="Check automatically"
          description="Looks for updates once a day."
          checked={on}
          onChange={setOn}
          layout="row"
        />
      );
    }
    render(<Setting />);
    const control = screen.getByRole("switch", { name: "Check automatically" });
    expect(control).toHaveAttribute("aria-checked", "false");
    expect(control).toHaveAccessibleDescription(
      "Looks for updates once a day.",
    );
    expect(control.parentElement).toHaveClass("ui-switch", "ui-switch--row");
    fireEvent.click(control);
    expect(control).toHaveAttribute("aria-checked", "true");
    fireEvent.click(screen.getByText("Check automatically"));
    expect(control).toHaveAttribute("aria-checked", "false");
  });

  it("stays put while disabled", () => {
    const change = vi.fn();
    render(<Switch label="Sync" checked={false} onChange={change} disabled />);
    fireEvent.click(screen.getByRole("switch", { name: "Sync" }));
    expect(change).not.toHaveBeenCalled();
  });
});

describe("TextField", () => {
  it("links the label, help and error to the input", () => {
    const ref = createRef<HTMLInputElement>();
    render(
      <TextField
        ref={ref}
        label="Project name"
        help="Shown in the sidebar."
        error="Enter a name."
        placeholder="Untitled"
        aria-describedby="outside-note"
        className="mb-4"
        inputClassName="font-mono"
      />,
    );
    const field = screen.getByRole("textbox", { name: "Project name" });
    expect(ref.current).toBe(field);
    expect(field).toHaveAttribute("placeholder", "Untitled");
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(field.getAttribute("aria-describedby")?.split(" ")).toHaveLength(3);
    expect(field).toHaveClass("ui-input", "ui-field-control", "font-mono");
    expect(field.parentElement).toHaveClass("ui-field", "mb-4");
    expect(screen.getByText("Enter a name.")).toHaveClass("ui-field-error");
  });

  it("renders a text area that is valid without an error", () => {
    const change = vi.fn();
    render(
      <TextField multiline rows={4} label="Notes" value="" onChange={change} />,
    );
    const area = screen.getByRole("textbox", { name: "Notes" });
    expect(area.tagName).toBe("TEXTAREA");
    expect(area).toHaveAttribute("rows", "4");
    expect(area).not.toHaveAttribute("aria-invalid");
    expect(area).not.toHaveAttribute("aria-describedby");
    fireEvent.change(area, { target: { value: "Draft" } });
    expect(change).toHaveBeenCalledOnce();
  });
});
