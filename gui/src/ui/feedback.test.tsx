import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import Badge from "./Badge";
import EmptyState from "./EmptyState";
import PageHeader from "./PageHeader";
import Skeleton from "./Skeleton";
import Spinner from "./Spinner";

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
