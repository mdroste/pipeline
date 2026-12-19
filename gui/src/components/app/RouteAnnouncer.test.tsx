import { act, render, screen } from "@testing-library/react";
import { useRef } from "react";
import { expect, it, vi } from "vitest";
import RouteAnnouncer from "./RouteAnnouncer";
import { routeLocation } from "./routeLocation";
import type { AppRoute } from "../../lib/router";

const setTitle = vi.hoisted(() => vi.fn(() => Promise.resolve()));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ setTitle }),
}));

function Shell({ route, page }: { route: AppRoute; page: React.ReactNode }) {
  const content = useRef<HTMLDivElement>(null);
  return (
    <>
      <nav>
        <button type="button">Sidebar row</button>
      </nav>
      <RouteAnnouncer
        location={routeLocation(route)}
        navigationKey={route.page}
        contentRef={content}
      />
      <div ref={content}>{page}</div>
    </>
  );
}

it("titles the window and moves focus from the sidebar to the new page's heading", () => {
  const { rerender } = render(
    <Shell route={{ page: "home" }} page={<h1>Home</h1>} />,
  );
  expect(document.title).toBe("Home — Pipeline");
  screen.getByRole("button", { name: "Sidebar row" }).focus();
  rerender(
    <Shell route={{ page: "history" }} page={<h1>Review history</h1>} />,
  );
  expect(document.title).toBe("Review history — Pipeline");
  expect(setTitle).toHaveBeenLastCalledWith("Review history — Pipeline");
  expect(screen.getByRole("heading", { name: "Review history" })).toHaveFocus();
  expect(screen.getByTestId("route-announcer")).toHaveTextContent("");
});

it("waits for a lazy page's heading", async () => {
  const { rerender } = render(
    <Shell route={{ page: "home" }} page={<h1>Home</h1>} />,
  );
  screen.getByRole("button", { name: "Sidebar row" }).focus();
  rerender(<Shell route={{ page: "settings" }} page={<p>Loading…</p>} />);
  expect(screen.getByRole("button", { name: "Sidebar row" })).toHaveFocus();
  rerender(<Shell route={{ page: "settings" }} page={<h1>Settings</h1>} />);
  await act(async () => {});
  expect(screen.getByRole("heading", { name: "Settings" })).toHaveFocus();
});

it("leaves focus in a text field the page owns and announces the page instead", () => {
  const field = (
    <>
      <h1>Conversation</h1>
      <textarea aria-label="Message" />
    </>
  );
  const { rerender } = render(<Shell route={{ page: "home" }} page={field} />);
  screen.getByRole("textbox", { name: "Message" }).focus();
  rerender(<Shell route={{ page: "dashboard" }} page={field} />);
  expect(screen.getByRole("textbox", { name: "Message" })).toHaveFocus();
  expect(screen.getByTestId("route-announcer")).toHaveTextContent("Dashboard");
});
