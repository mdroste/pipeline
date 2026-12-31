import { createRef } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import Notice from "./Notice";
import Banner from "./Banner";
import Tag from "./Tag";

describe("Notice", () => {
  it("is silent by default and draws the tone on .ui-notice", () => {
    const { container } = render(
      <Notice tone="warning" title="Large file.">
        Reading it can take a minute.
      </Notice>,
    );
    const notice = container.firstElementChild as HTMLElement;
    expect(notice).not.toHaveAttribute("role");
    expect(notice).toHaveClass("ui-notice", "ui-notice--warning");
    expect(notice).toHaveTextContent(
      "Large file.Reading it can take a minute.",
    );
  });

  it("announces an error only when asked, with its action and dismiss", () => {
    const retry = vi.fn();
    const dismiss = vi.fn();
    const ref = createRef<HTMLDivElement>();
    render(
      <Notice
        ref={ref}
        tone="error"
        role="alert"
        action={<button onClick={retry}>Retry</button>}
        onDismiss={dismiss}
      >
        Couldn’t load the notes.
      </Notice>,
    );
    const alert = screen.getByRole("alert");
    expect(ref.current).toBe(alert);
    expect(alert).toHaveClass("ui-notice--error");
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(retry).toHaveBeenCalledOnce();
    expect(dismiss).toHaveBeenCalledOnce();
  });

  it("defaults to the neutral information tone", () => {
    const { container } = render(<Notice>Saved copies stay local.</Notice>);
    expect(container.firstElementChild).toHaveClass("ui-notice--info");
  });

  it("can sit in a form as a line of text without a box", () => {
    render(
      <Notice
        variant="inline"
        tone="error"
        role="alert"
        action={<button>Retry</button>}
      >
        Couldn’t read the folder.
      </Notice>,
    );
    const alert = screen.getByRole("alert");
    expect(alert).toHaveClass("ui-notice--error", "ui-notice--inline");
    expect(alert).toContainElement(
      screen.getByRole("button", { name: "Retry" }),
    );
  });
});

describe("Banner", () => {
  it("is a status bar with the tone’s icon, title, actions and dismiss", () => {
    const dismiss = vi.fn();
    render(
      <Banner
        tone="warning"
        title="Model usage limit reached."
        actions={<button>Fallback settings</button>}
        onDismiss={dismiss}
        dismissLabel="Dismiss usage notice"
        data-tauri-drag-region="deep"
      >
        Pipeline continued with the backup model.
      </Banner>,
    );
    const banner = screen.getByRole("status");
    expect(banner).toHaveClass("ui-banner", "ui-banner--warning");
    expect(banner).toHaveAttribute("data-tauri-drag-region", "deep");
    expect(banner).toHaveTextContent(
      "Model usage limit reached. Pipeline continued with the backup model.",
    );
    expect(banner.querySelector("svg.ui-banner-icon")).not.toBeNull();
    fireEvent.click(
      screen.getByRole("button", { name: "Dismiss usage notice" }),
    );
    expect(dismiss).toHaveBeenCalledOnce();
  });

  it("can be an alert without an icon or dismiss", () => {
    render(
      <Banner tone="danger" role="alert" icon={null}>
        Couldn’t save your work.
      </Banner>,
    );
    const banner = screen.getByRole("alert");
    expect(banner).toHaveClass("ui-banner--danger");
    expect(banner.querySelector("svg")).toBeNull();
    expect(screen.queryByRole("button")).toBeNull();
  });
});

describe("Tag", () => {
  it("is a quiet neutral pill unless a status tone is given", () => {
    render(
      <>
        <Tag>Draft</Tag>
        <Tag tone="ok">Done</Tag>
        <Tag tone="attention">Needs you</Tag>
      </>,
    );
    expect(screen.getByText("Draft")).toHaveClass("ui-tag", "ui-tone-idle");
    expect(screen.getByText("Done")).toHaveClass("ui-tone-success");
    expect(screen.getByText("Needs you")).toHaveClass("ui-tone-attention");
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("is a toggle button with pressed", () => {
    const toggle = vi.fn();
    render(
      <>
        <Tag pressed onClick={toggle}>
          Claude
        </Tag>
        <Tag pressed={false} disabled onClick={toggle}>
          ChatGPT
        </Tag>
      </>,
    );
    const claude = screen.getByRole("button", { name: "Claude" });
    expect(claude).toHaveAttribute("aria-pressed", "true");
    expect(claude).toHaveAttribute("type", "button");
    expect(claude).toHaveClass("ui-tag", "ui-tag--toggle");
    fireEvent.click(claude);
    const chatgpt = screen.getByRole("button", { name: "ChatGPT" });
    expect(chatgpt).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(chatgpt);
    expect(toggle).toHaveBeenCalledOnce();
  });
});
