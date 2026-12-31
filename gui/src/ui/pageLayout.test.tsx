import { readFileSync } from "node:fs";
import { fireEvent, render, screen, within } from "@testing-library/react";
import postcss from "postcss";
import { beforeEach, describe, expect, it, vi } from "vitest";
import Card from "./Card";
import ExternalLink from "./ExternalLink";
import { Fact, Facts } from "./Facts";
import Field from "./Field";
import PageHeader from "./PageHeader";
import Progress from "./Progress";
import SectionHeading from "./SectionHeading";
import Select from "./Select";

const open = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-shell", () => ({ open }));

const css = (path: string) =>
  postcss.parse(readFileSync(new URL(path, import.meta.url), "utf8"));

/** The declared value of `prop` in the rule whose selectors include `selector`. */
function declared(sheet: postcss.Root, selector: string, prop: string) {
  const values: string[] = [];
  sheet.walkRules((rule) => {
    if (rule.selectors.includes(selector))
      rule.walkDecls(prop, (decl) => void values.push(decl.value));
  });
  return values;
}

describe("PageHeader sizes", () => {
  it("gives every page title one size, and a larger one only when asked", () => {
    const page = css("./page.css");
    for (const selector of [
      ".ui-workspace-title",
      ".ui-page-header :is(h1, h2)",
    ])
      expect(declared(page, selector, "font-size")).toEqual([
        "var(--ui-text-display)",
      ]);
    render(<PageHeader variant="large" title="Home" />);
    expect(
      screen.getByRole("heading", { level: 1, name: "Home" }).closest("header"),
    ).toHaveClass("ui-page-header--large");
  });
});

describe("SectionHeading", () => {
  it("renders the level it is given, whatever its look", () => {
    render(
      <>
        <SectionHeading level={2} action={<button>Add</button>}>
          Papers
        </SectionHeading>
        <SectionHeading level={3} look="label">
          Archived
        </SectionHeading>
      </>,
    );
    const title = screen.getByRole("heading", { level: 2, name: "Papers" });
    expect(title).toHaveClass("ui-section-title");
    expect(
      within(title.parentElement!).getByRole("button", { name: "Add" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { level: 3, name: "Archived" }),
    ).toHaveClass("ui-section-label");
  });
});

describe("Card", () => {
  it("is a region named by its title, and plain without one", () => {
    const { rerender } = render(<Card title="Disk use">12 GB</Card>);
    expect(screen.getByRole("region", { name: "Disk use" })).toHaveClass(
      "ui-page-card",
    );
    rerender(<Card>12 GB</Card>);
    expect(screen.queryByRole("region")).not.toBeInTheDocument();
  });

  it("is the only one of the two with a border", () => {
    const layout = css("./layout.css");
    expect(declared(layout, ".ui-page-card", "border")).toHaveLength(1);
    expect(declared(layout, ".ui-well", "border")).toEqual([]);
  });
});

describe("Field", () => {
  it("names a control that is not a text box, and describes it", () => {
    render(
      <Field label="Paper" help="The main file." error="Choose a paper.">
        {(field) => (
          <>
            <Select
              id={field.id}
              labelledBy={field.labelId}
              value="a"
              onChange={() => {}}
              options={[{ value: "a", label: "main.tex" }]}
            />
            <input
              aria-label="Page"
              aria-describedby={field.describedBy}
              aria-invalid={field.invalid}
            />
          </>
        )}
      </Field>,
    );
    expect(screen.getByRole("combobox", { name: /Paper/ })).toHaveAttribute(
      "id",
      screen.getByText("Paper").getAttribute("for"),
    );
    const page = screen.getByRole("textbox", { name: "Page" });
    expect(page).toHaveAccessibleDescription("The main file. Choose a paper.");
    expect(page).toBeInvalid();
  });
});

describe("Facts", () => {
  it("is a description list in either layout", () => {
    render(
      <>
        <Facts>
          <Fact label="Model">GPT-5</Fact>
        </Facts>
        <Facts layout="inline">
          <Fact label="Pages">42</Fact>
        </Facts>
      </>,
    );
    expect(screen.getByText("Model").tagName).toBe("DT");
    expect(screen.getByText("GPT-5").tagName).toBe("DD");
    expect(screen.getByText("Model").closest("dl")).toHaveClass(
      "ui-facts--rows",
    );
    expect(screen.getByText("Pages").closest("dl")).toHaveClass(
      "ui-facts--inline",
    );
  });
});

describe("Progress", () => {
  it("gives its value, held to its range", () => {
    render(<Progress label="Download" value={150} max={200} />);
    const bar = screen.getByRole("progressbar", { name: "Download" });
    expect(bar).toHaveAttribute("aria-valuenow", "150");
    expect(bar).toHaveAttribute("aria-valuemax", "200");
    expect(bar.firstElementChild).toHaveStyle({ width: "75%" });
  });

  it("has no value while the end is not known", () => {
    render(<Progress label="Installing" />);
    const bar = screen.getByRole("progressbar", { name: "Installing" });
    expect(bar).not.toHaveAttribute("aria-valuenow");
    expect(bar.firstElementChild).toHaveClass(
      "animate-pulse",
      "motion-reduce:animate-none",
    );
  });
});

describe("ExternalLink", () => {
  beforeEach(() => {
    open.mockReset();
  });

  it("opens the browser and says that it will", () => {
    open.mockResolvedValue(undefined);
    render(
      <ExternalLink url="https://example.org/key">Get a key</ExternalLink>,
    );
    const link = screen.getByRole("link", { name: "Get a key" });
    expect(link).toHaveAccessibleDescription("Opens in your browser");
    fireEvent.click(link);
    expect(open).toHaveBeenCalledWith("https://example.org/key");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("shows the address when the browser does not open", async () => {
    open.mockRejectedValue(new Error("no browser"));
    render(
      <ExternalLink url="https://example.org/key/" look="button">
        Get a key
      </ExternalLink>,
    );
    fireEvent.click(screen.getByRole("link", { name: "Get a key" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t open your browser. Go to example.org/key.",
    );
  });
});

describe("marks and changed text", () => {
  it("stay neutral, except the color of what was removed", () => {
    const app = css("../App.css");
    for (const token of ["--ui-hover-strong", "--ui-mark", "--ui-diff-add"])
      expect(declared(app, ":root", token), token).toEqual([
        expect.stringMatching(/^color-mix\(in srgb, var\(--ui-text\) \d+%/),
      ]);
    expect(declared(app, ":root", "--ui-diff-del")).toEqual([
      expect.stringContaining("var(--ui-danger)"),
    ]);
  });
});
