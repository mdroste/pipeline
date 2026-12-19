import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useRef } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { useTutorialSpotlight } from "./useTutorialSpotlight";
import Select from "../../ui/Select";
import { chooseOption } from "../../test/selectHelpers";

afterEach(cleanup);

function Tutorial() {
  const root = useRef<HTMLDivElement>(null);
  const coach = useRef<HTMLElement>(null);
  useTutorialSpotlight(root, coach, "[data-target]", true, 0);
  return (
    <div ref={root}>
      <section ref={coach}>Coach</section>
      <button data-target>Target</button>
    </div>
  );
}

it("leaves the window's caption buttons and title bar usable", () => {
  const close = vi.fn();
  const appButton = vi.fn();
  render(
    <>
      <div role="group" aria-label="Window controls" data-window-chrome>
        <button onClick={close}>Close</button>
      </div>
      <div data-testid="title-bar" data-tauri-drag-region="deep">
        <button>View</button>
      </div>
      <main>
        <button onClick={appButton}>App action</button>
      </main>
      <Tutorial />
    </>,
  );
  const controls = screen.getByRole("group", { name: "Window controls" });
  expect(controls.closest("[inert]")).toBeNull();
  fireEvent.click(screen.getByText("Close"));
  expect(close).toHaveBeenCalledOnce();

  // The bar still moves the window; its own controls stay off limits.
  expect(screen.getByTestId("title-bar").closest("[inert]")).toBeNull();
  expect(screen.getByText("View").closest("[inert]")).not.toBeNull();

  expect(screen.getByText("App action").closest("[inert]")).not.toBeNull();
  fireEvent.click(screen.getByText("App action"));
  expect(appButton).not.toHaveBeenCalled();
});

it("lets the target's own list, portaled elsewhere, take clicks", async () => {
  const user = userEvent.setup();
  const choose = vi.fn();
  function Spotlit() {
    const root = useRef<HTMLDivElement>(null);
    const coach = useRef<HTMLElement>(null);
    useTutorialSpotlight(root, coach, "[data-target]", true, 0);
    return (
      <div ref={root}>
        <section ref={coach}>Coach</section>
        <div data-target>
          <Select
            label="Filter"
            value="all"
            onChange={choose}
            options={[
              { value: "all", label: "All" },
              { value: "open", label: "Open" },
            ]}
          />
        </div>
      </div>
    );
  }
  render(<Spotlit />);
  await chooseOption(
    user,
    screen.getByRole("combobox", { name: "Filter" }),
    "Open",
  );
  expect(choose).toHaveBeenCalledWith("open");
});
