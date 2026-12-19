import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { ErrorNotice, Select } from "./shared";

vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));

afterEach(() => {
  delete (Element.prototype as Partial<Element>).scrollIntoView;
});

it("shows a failed action as an error notice and brings it into view", () => {
  const scroll = vi.fn();
  Element.prototype.scrollIntoView = scroll;
  const view = render(<ErrorNotice error={null} />);
  expect(screen.queryByRole("alert")).toBeNull();
  view.rerender(<ErrorNotice error="Couldn't save the response." />);
  const alert = screen.getByRole("alert");
  expect(alert).toHaveClass("ui-notice", "ui-notice--error");
  expect(alert).toHaveTextContent("Couldn't save the response.");
  expect(alert).toHaveTextContent("GitHub Issues");
  expect(scroll.mock.contexts).toContain(alert);
});

it("offers the placeholder as a way to clear a labeled choice", () => {
  const onChange = vi.fn();
  render(
    <Select
      label="Revision task"
      value="task"
      onChange={onChange}
      placeholder="No task"
      options={[{ value: "task", label: "Rerun Table 3" }]}
    />,
  );
  const choice = screen.getByRole("combobox", { name: "Revision task" });
  expect(choice).toHaveTextContent("Rerun Table 3");
  fireEvent.click(choice);
  fireEvent.click(screen.getByRole("option", { name: "No task" }));
  expect(onChange).toHaveBeenCalledWith("");
});
