import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import ValidatedNumber from "./ValidatedNumber";

it.each([
  [1, "2.5", "Enter a number from 0 to 1000 without decimals."],
  [
    0.1,
    "2.55",
    "Enter a number from 0 to 1000 with at most one decimal place.",
  ],
])("says how many decimals a step of %s takes", (step, typed, message) => {
  const change = vi.fn();
  render(
    <ValidatedNumber
      label="Limit"
      value={5}
      max={1000}
      step={step}
      onChange={change}
    />,
  );
  const field = screen.getByLabelText("Limit");
  fireEvent.change(field, { target: { value: typed } });
  fireEvent.blur(field);
  expect(screen.getByRole("alert")).toHaveTextContent(message);
  expect(change).not.toHaveBeenCalled();
});
