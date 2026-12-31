import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import Badge from "./Badge";
import EmptyState from "./EmptyState";
import PageHeader from "./PageHeader";
import Skeleton from "./Skeleton";
import Spinner from "./Spinner";
import WorkStatus from "./WorkStatus";

describe("Spinner", () => {
  it("names what is loading in a status, with a readable ring and label", () => {
    render(<Spinner label="Loading changes…" />);
    const status = screen.getByRole("status");
    expect(status).toHaveTextContent("Loading changes…");
    expect(status.className).toContain("text-ink-muted");
    const ring = status.querySelector('[aria-hidden="true"]')!;
    expect(ring.className).toContain("border-t-ink-muted");
    expect(ring.className).not.toMatch(/gray-\d/);
  });

  it("falls back to a generic label, inline as well", () => {
    render(<Spinner inline />);
    expect(screen.getByRole("status")).toHaveTextContent("Loading…");
  });

  it("is announced at once but fades in only after a short delay", () => {
    render(<Spinner label="Loading notes…" />);
    const status = screen.getByRole("status");
    expect(status).toHaveTextContent("Loading notes…");
    expect(status.className).toContain("animate-ui-reveal");
    expect(status.style.animationDelay).toBe("300ms");
  });

  it("shows at once with delay 0", () => {
    render(<Spinner label="Starting review…" delay={0} inline />);
    const status = screen.getByRole("status");
    expect(status.className).not.toContain("animate-ui-reveal");
    expect(status.style.animationDelay).toBe("");
  });
});

describe("Skeleton", () => {
  it("names the rows it stands for and waits before it shows", () => {
    render(<Skeleton label="Loading files…" lines={2} />);
    const status = screen.getByRole("status", { name: "Loading files…" });
    expect(status.className).toContain("animate-ui-reveal");
    expect(status.style.animationDelay).toBe("300ms");
    expect(status.querySelectorAll('[aria-hidden="true"]')).toHaveLength(2);
  });
});

describe("Badge", () => {
  it("names a dot-only status as an image", () => {
    render(<Badge kind="attention" label="Needs your approval" />);
    expect(
      screen.getByRole("img", { name: "Needs your approval" }),
    ).toHaveClass("ui-status-dot", "ui-status--attention");
  });

  it("hides an unnamed dot that only repeats nearby text", () => {
    const { container } = render(<Badge kind="running" label="" />);
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
    expect(container.querySelector(".ui-status-dot")).toHaveAttribute(
      "aria-hidden",
      "true",
    );
  });

  it("shows the word beside the dot when asked", () => {
    render(<Badge kind="ok" label="Finished" showLabel />);
    expect(screen.getByText("Finished")).toHaveClass("ui-status--ok");
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
  });
});

describe("WorkStatus", () => {
  it("says the state in words without a size", () => {
    render(<WorkStatus state="cancelled" />);
    expect(screen.getByText("Stopped")).toHaveClass("ui-status--idle");
  });

  it("draws one named sign for each state in a row", () => {
    const states = [
      ["running", "Running", ".ui-status-ring"],
      ["queued", "Queued", ".ui-status-ring--waiting"],
      ["paused", "Paused", "svg"],
      ["done", "Finished", "svg"],
      ["partial", "Partial result", "svg"],
      ["failed", "Failed", "svg"],
      ["cancelled", "Stopped", "svg"],
    ] as const;
    for (const [state, name, mark] of states) {
      const { unmount } = render(<WorkStatus size="row" state={state} />);
      const sign = screen.getByRole("img", { name });
      expect(sign).toHaveClass("ui-status-sign");
      expect(sign.querySelector(mark)).not.toBeNull();
      unmount();
    }
  });

  it("marks finished work that has not been opened with a dot", () => {
    render(<WorkStatus size="row" state="done" unseen />);
    expect(screen.getByRole("img", { name: "Finished" })).toHaveClass(
      "ui-status-dot--row",
      "ui-status--ok",
    );
  });

  it("is a dot in a tab, hidden when the tab says the state itself", () => {
    const { container } = render(
      <WorkStatus size="tab" state="running" label="" />,
    );
    expect(screen.queryByRole("img")).toBeNull();
    expect(container.firstElementChild).toHaveClass(
      "ui-status-dot",
      "ui-status-dot--live",
    );
    expect(container.firstElementChild).toHaveAttribute("aria-hidden", "true");
  });
});

describe("EmptyState", () => {
  it("keeps the single action in the compact sidebar version", () => {
    render(
      <EmptyState
        compact
        title="No conversations yet."
        action={<button>New conversation</button>}
      />,
    );
    expect(screen.getByText("No conversations yet.")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "New conversation" }),
    ).toBeInTheDocument();
  });
});

describe("PageHeader", () => {
  it("draws the compact variant for pages that need the room", () => {
    render(
      <PageHeader
        title="Dashboard"
        variant="compact"
        action={<button>Scope</button>}
      />,
    );
    const heading = screen.getByRole("heading", {
      level: 1,
      name: "Dashboard",
    });
    expect(heading.closest("header")).toHaveClass(
      "ui-page-header",
      "ui-page-header--compact",
    );
  });
});
