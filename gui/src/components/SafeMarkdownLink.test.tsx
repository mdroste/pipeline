import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import SafeMarkdownLink, { safeExternalHref } from "./SafeMarkdownLink";
import { FileNavigationScope } from "./file-workspace/FileNavigation";

const openExternal = vi.hoisted(() => vi.fn());
const notify = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openExternal }));
vi.mock("./DialogService", () => ({ notify }));

describe("SafeMarkdownLink", () => {
  beforeEach(() => {
    openExternal.mockReset();
    openExternal.mockResolvedValue(undefined);
    notify.mockReset();
  });

  it.each([
    ["http", "http://example.com/paper"],
    ["https", "https://example.com/paper"],
    ["mailto", "mailto:editor@example.com"],
  ])("opens an allowed %s link outside the WebView", (_scheme, href) => {
    render(<SafeMarkdownLink href={href}>External source</SafeMarkdownLink>);
    const link = screen.getByRole("link", { name: "External source" });
    const event = new MouseEvent("click", {
      bubbles: true,
      cancelable: true,
    });

    link.dispatchEvent(event);

    expect(event.defaultPrevented).toBe(true);
    expect(openExternal).toHaveBeenCalledOnce();
    expect(openExternal).toHaveBeenCalledWith(href);
  });

  it.each([
    "javascript:alert(document.domain)",
    "file:///Users/example/private.txt",
    "custom-scheme://dangerous/action",
    "/relative/path",
    "//example.com/protocol-relative",
  ])("renders an unsafe or local URL inert: %s", (href) => {
    render(<SafeMarkdownLink href={href}>Untrusted target</SafeMarkdownLink>);

    expect(
      screen.queryByRole("link", { name: "Untrusted target" }),
    ).not.toBeInTheDocument();
    fireEvent.click(screen.getByText("Untrusted target"));
    expect(openExternal).not.toHaveBeenCalled();
  });

  it("preserves same-document fragments without invoking the shell", () => {
    render(<SafeMarkdownLink href="#footnote-1">Footnote</SafeMarkdownLink>);
    const link = screen.getByRole("link", { name: "Footnote" });

    expect(link).toHaveAttribute("href", "#footnote-1");
    fireEvent.click(link);
    expect(openExternal).not.toHaveBeenCalled();
  });

  it("opens absolute PDF and source links through the registered project", () => {
    const open = vi.fn();
    const navigation = {
      path: "conversation.md",
      root: "/Users/example/Research Project",
      open,
      image: vi.fn(),
    };
    render(
      <FileNavigationScope value={navigation}>
        <SafeMarkdownLink href="/Users/example/Research Project/output.pdf#page=2">
          PDF
        </SafeMarkdownLink>
        <SafeMarkdownLink href="/Users/example/Research Project/source.tex#L14">
          Source
        </SafeMarkdownLink>
        <SafeMarkdownLink href="/Users/example/private.txt">
          Outside
        </SafeMarkdownLink>
      </FileNavigationScope>,
    );

    fireEvent.click(screen.getByRole("link", { name: "PDF" }));
    fireEvent.click(screen.getByRole("link", { name: "Source" }));

    expect(open).toHaveBeenNthCalledWith(1, {
      path: "output.pdf",
      page: 2,
    });
    expect(open).toHaveBeenNthCalledWith(2, {
      path: "source.tex",
      line: 14,
    });
    expect(
      screen.queryByRole("link", { name: "Outside" }),
    ).not.toBeInTheDocument();
    expect(openExternal).not.toHaveBeenCalled();
  });

  it("delegates an unfiled absolute path to its conversation boundary", () => {
    const openAbsolute = vi.fn();
    render(
      <FileNavigationScope
        value={{
          path: "conversation.md",
          open: vi.fn(),
          openAbsolute,
          image: vi.fn(),
        }}
      >
        <SafeMarkdownLink href="/private/conversation/output.pdf#page=2">
          Generated PDF
        </SafeMarkdownLink>
      </FileNavigationScope>,
    );

    fireEvent.click(screen.getByRole("link", { name: "Generated PDF" }));

    expect(openAbsolute).toHaveBeenCalledWith({
      path: "/private/conversation/output.pdf",
      page: 2,
    });
    expect(openExternal).not.toHaveBeenCalled();
  });

  it("reports a shell failure instead of silently dropping the click", async () => {
    openExternal.mockRejectedValueOnce(new Error("viewer unavailable"));
    render(
      <SafeMarkdownLink href="https://example.com/paper">
        External source
      </SafeMarkdownLink>,
    );

    fireEvent.click(screen.getByRole("link", { name: "External source" }));

    await waitFor(() => {
      expect(notify).toHaveBeenCalledWith(
        "Couldn’t open the external link. viewer unavailable",
        "error",
      );
    });
  });

  it("rejects malformed absolute URLs before rendering", () => {
    expect(safeExternalHref("https://")).toBeNull();
    expect(safeExternalHref("java\nscript:alert(1)")).toBeNull();
    expect(safeExternalHref(undefined)).toBeNull();
  });

  it("reports a structured open failure by its message", async () => {
    const navigation = {
      path: "notes/index.md",
      root: "/project",
      open: vi.fn().mockRejectedValue({ message: "Missing" }),
      image: vi.fn(),
    };
    render(
      <FileNavigationScope value={navigation}>
        <SafeMarkdownLink href="draft.md">Draft</SafeMarkdownLink>
      </FileNavigationScope>,
    );
    fireEvent.click(screen.getByRole("link", { name: "Draft" }));
    await waitFor(() =>
      expect(notify).toHaveBeenCalledWith(
        "Couldn’t open this file. Missing",
        "error",
      ),
    );
  });
});
