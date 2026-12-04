import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { PageBrowser } from "./PageNavigator";
import { pageSelection } from "./navigation";

const index = { count: 20, digit_width: 3, extension: "jpg", total_bytes: 1 };

it("cancels a typed page on Escape instead of opening it", () => {
  const onSelect = vi.fn();
  render(
    <PageBrowser
      items={[]}
      index={index}
      selected={pageSelection(3)}
      onSelect={onSelect}
    />,
  );
  const box = screen.getByRole("textbox", { name: "Page number" });
  box.focus();
  fireEvent.change(box, { target: { value: "12" } });
  fireEvent.keyDown(box, { key: "Escape" });
  expect(onSelect).not.toHaveBeenCalled();
  expect(box).toHaveValue("3");

  box.focus();
  fireEvent.change(box, { target: { value: "7" } });
  fireEvent.blur(box);
  expect(onSelect).toHaveBeenCalledWith(pageSelection(7));
});
