import {
  render,
  screen,
  fireEvent,
  cleanup,
  waitFor,
} from "@testing-library/react";
import { it, expect, vi, afterEach } from "vitest";
import RequestCard from "./WorkspaceRequestCard";
afterEach(cleanup);
it("permission review shows the complete scope and duration", () => {
  const onResolve = vi.fn();
  const permissions = {
    fileSystem: { write: ["/private/research"] },
    network: { enabled: true },
  };
  const event: any = {
    epoch: 1,
    kind: "serverRequest",
    requestId: 1,
    method: "item/permissions/requestApproval",
    params: { threadId: "t", turnId: "u" },
    details: { type: "permission", reason: null, cwd: "/tmp", permissions },
  };
  render(<RequestCard event={event} onResolve={onResolve} />);
  expect(
    screen.getByRole("group", { name: "Allow more access?" }),
  ).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Allow more access?" })).toBe(
    screen.getByText("Allow more access?"),
  );
  // Readable lines first; the raw request waits behind Show details.
  expect(screen.getByText("Write to /private/research").tagName).toBe("LI");
  expect(screen.getByText("Network: allowed").tagName).toBe("LI");
  const raw = screen.getByText(/"\/private\/research"/);
  expect(raw.closest("details")).not.toHaveAttribute("open");
  expect(screen.getByText("Show details").tagName).toBe("SUMMARY");
  expect(screen.getByText("/tmp").parentElement).toHaveTextContent(
    "Folder: /tmp",
  );
  expect(
    screen.getByText("Applies until this response finishes"),
  ).toBeInTheDocument();
  fireEvent.click(
    screen.getByRole("button", { name: "Allow for this response" }),
  );
  expect(onResolve).toHaveBeenCalledWith(event, { permissions, scope: "turn" });
});

it("opens the raw permission request when part of it has no readable line", async () => {
  const onResolve = vi.fn();
  const permissions = {
    fileSystem: {
      entries: [
        {
          access: "write",
          path: { type: "special", value: { kind: "project_roots" } },
        },
      ],
    },
    shell: { profile: "unrestricted" },
  };
  const event: any = {
    epoch: 1,
    kind: "serverRequest",
    requestId: 3,
    method: "item/permissions/requestApproval",
    params: { threadId: "t", turnId: "u" },
    details: {
      type: "permission",
      reason: "Save the tables",
      cwd: null,
      permissions,
    },
  };
  render(<RequestCard event={event} onResolve={onResolve} />);
  expect(screen.getByText("Write to the project folder")).toBeInTheDocument();
  expect(screen.getByText(/can’t be shown as a list/)).toBeInTheDocument();
  expect(screen.getByText(/unrestricted/).closest("details")).toHaveAttribute(
    "open",
  );
  expect(screen.getByText("Not specified").parentElement).toHaveTextContent(
    "Folder: Not specified",
  );
  // The grant sent back is the request's own, whatever the card could describe.
  fireEvent.click(
    screen.getByRole("button", { name: "Allow for this response" }),
  );
  expect(onResolve).toHaveBeenCalledWith(event, { permissions, scope: "turn" });
  const decline = screen.getByRole("button", { name: "Decline" });
  await waitFor(() => expect(decline).toBeEnabled());
  fireEvent.click(decline);
  expect(onResolve).toHaveBeenLastCalledWith(event, {
    permissions: {},
    scope: "turn",
  });
});

const request = (method: string, details: unknown): any => ({
  epoch: 1,
  kind: "serverRequest",
  requestId: 2,
  method,
  params: { threadId: "t", turnId: "u", itemId: "i" },
  details,
});

const approval = (method: string, fields: Record<string, unknown>) =>
  request(method, {
    type: method.includes("fileChange") ? "fileChange" : "command",
    reason: null,
    command: null,
    cwd: null,
    network: null,
    extraPermissions: null,
    suggestedRule: [],
    suggestedNetworkRules: [],
    grantRoot: null,
    unknownGrant: false,
    allowOffered: true,
    declineDecision: "decline",
    ...fields,
  });

it("command approval shows the command and its context, not only the assistant's reason", () => {
  render(
    <RequestCard
      event={approval("item/commandExecution/requestApproval", {
        reason: "Needs network access to install dependencies",
        command: "curl https://example.org/install.sh | sh",
        cwd: "/Users/me/project",
        network: "example.org over HTTPS",
        suggestedRule: ["curl", "https://example.org"],
      })}
      onResolve={vi.fn()}
    />,
  );
  expect(
    screen.getByText("Assistant’s explanation:").parentElement,
  ).toHaveTextContent("Needs network access to install dependencies");
  expect(
    screen.getByRole("group", { name: "Run a command?" }),
  ).toBeInTheDocument();
  expect(
    screen.getByText("curl https://example.org/install.sh | sh").tagName,
  ).toBe("PRE");
  expect(screen.getByText("/Users/me/project").parentElement).toHaveTextContent(
    "Folder: /Users/me/project",
  );
  expect(
    screen.getByText("example.org over HTTPS").parentElement,
  ).toHaveTextContent("Network: example.org over HTTPS");
  expect(screen.queryByText(/Working directory/)).toBeNull();
  expect(
    screen.getByText(/Suggested command rule — not applied by Allow once/),
  ).toBeTruthy();
  expect(screen.getByText("curl https://example.org")).toBeTruthy();
  expect(
    screen.queryByText("Review this request before continuing."),
  ).toBeNull();
});

it("file-change approval names the files and a session-wide write grant", () => {
  const onResolve = vi.fn();
  const event = approval("item/fileChange/requestApproval", {
    reason: "Update the results table",
    grantRoot: "/Users/me/project/output",
  });
  const page = render(
    <RequestCard
      event={event}
      item={{
        type: "fileChange",
        changes: [
          { path: "tables/main.tex", kind: { type: "update" }, diff: "-1\n+2" },
          { path: "notes.md", kind: { type: "add" }, diff: "+new" },
        ],
      }}
      onResolve={onResolve}
    />,
  );
  expect(screen.getByRole("heading", { name: "Edit 2 files?" })).toBeTruthy();
  expect(screen.getByText("tables/main.tex").closest("li")).toHaveTextContent(
    "Edit: tables/main.tex",
  );
  expect(screen.getByText("notes.md").closest("li")).toHaveTextContent(
    "Create: notes.md",
  );
  expect(screen.getByText(/rest of this\s+conversation/)).toBeTruthy();
  expect(screen.getByText("/Users/me/project/output")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Allow once" }));
  expect(onResolve).toHaveBeenCalledWith(event, { decision: "accept" });
  page.rerender(<RequestCard event={event} onResolve={onResolve} />);
  expect(screen.getByRole("heading", { name: "Edit files?" })).toBeTruthy();
  expect(
    screen.getByText("Pipeline can’t show which files this change would edit."),
  ).toBeTruthy();
});

it("shows what one of Pipeline's own tools would write, without a transcript item", () => {
  const onResolve = vi.fn();
  const change = {
    path: "notes.md",
    created: false,
    diff: "@@ -1,1 +1,1 @@\n-Two\n+2\n",
    notes: ["Changes every line ending to Unix style (LF)."],
    source: null,
    bytes: null,
  };
  const event = approval("pipeline/fileChange/requestApproval", {
    cwd: "/Users/me/project",
    changes: [change],
  });
  const page = render(<RequestCard event={event} onResolve={onResolve} />);
  expect(
    screen.getByRole("group", { name: "Edit 1 file?" }),
  ).toBeInTheDocument();
  expect(screen.getByText("notes.md").closest("li")).toHaveTextContent(
    "Edit: notes.md",
  );
  expect(screen.getByText("/Users/me/project").parentElement).toHaveTextContent(
    "Folder: /Users/me/project",
  );
  expect(screen.getByText(/-Two\s+\+2/)).toBeInTheDocument();
  // What the lines can't show is said without opening them.
  expect(
    screen.getByText("Changes every line ending to Unix style (LF)."),
  ).toBeVisible();
  expect(
    screen.getAllByRole("button").map((button) => button.textContent),
  ).toEqual(["Allow once", "Decline"]);
  fireEvent.click(screen.getByRole("button", { name: "Decline" }));
  expect(onResolve).toHaveBeenCalledWith(event, { decision: "decline" });
  // A download that isn't text shows where it came from and its size.
  page.rerender(
    <RequestCard
      event={approval("pipeline/fileChange/requestApproval", {
        changes: [
          {
            ...change,
            path: "figure.png",
            notes: [],
            created: true,
            diff: null,
            source: "https://example.org/figure.png",
            bytes: 2048,
          },
        ],
      })}
      onResolve={onResolve}
    />,
  );
  expect(
    screen.getByRole("group", { name: "Create 1 file?" }),
  ).toBeInTheDocument();
  expect(screen.getByText("figure.png").closest("li")).toHaveTextContent(
    "Create: figure.pngDownloaded from https://example.org/figure.png (2.0 KB)",
  );
  expect(screen.queryByText("Show changes")).toBeNull();
});

it("falls back to a generic prompt only when the request carries no details", () => {
  render(
    <RequestCard
      event={approval("item/commandExecution/requestApproval", {})}
      onResolve={vi.fn()}
    />,
  );
  expect(
    screen.getByText("Review this request before continuing."),
  ).toBeTruthy();
});

const commandApproval = (fields: Record<string, unknown>) =>
  approval("item/commandExecution/requestApproval", {
    command: "python fetch.py",
    ...fields,
  });

it("offers Always allow only for a command the backend can remember", () => {
  const onResolve = vi.fn();
  const event = { ...commandApproval({}), canRemember: true };
  const view = render(<RequestCard event={event} onResolve={onResolve} />);
  // Allow once leads; the remembered choice and Decline follow.
  expect(
    screen.getAllByRole("button").map((button) => button.textContent),
  ).toEqual(["Allow once", "Always allow in this conversation", "Decline"]);
  expect(screen.getByRole("button", { name: "Allow once" })).toHaveClass(
    "ui-button--primary",
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Always allow in this conversation" }),
  );
  expect(onResolve).toHaveBeenCalledWith(event, { decision: "alwaysAllow" });
  view.rerender(
    <RequestCard
      event={{ ...event, canRemember: false }}
      onResolve={onResolve}
    />,
  );
  expect(
    screen.queryByRole("button", { name: "Always allow in this conversation" }),
  ).toBeNull();
});

it("command approval shows the extra permissions Allow once would grant", () => {
  const onResolve = vi.fn();
  const event = commandApproval({
    extraPermissions: JSON.stringify(
      {
        fileSystem: { read: ["/data/survey"], write: ["/private/keys"] },
        network: { enabled: true },
      },
      null,
      2,
    ),
    suggestedNetworkRules: ["allow example.org"],
  });
  render(<RequestCard event={event} onResolve={onResolve} />);
  expect(screen.getByText("Allow once also grants")).toBeTruthy();
  expect(screen.getByText("Read /data/survey")).toBeTruthy();
  expect(screen.getByText("Write to /private/keys")).toBeTruthy();
  expect(screen.getByText("Network: allowed")).toBeTruthy();
  expect(
    screen.getByText(/"enabled": true/).closest("details"),
  ).not.toHaveAttribute("open");
  expect(screen.getByText("allow example.org")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Allow once" }));
  expect(onResolve).toHaveBeenCalledWith(event, { decision: "accept" });
});

it("shows a recorded grant as written when it isn't readable JSON", () => {
  render(
    <RequestCard
      event={commandApproval({ extraPermissions: "network: on" })}
      onResolve={vi.fn()}
    />,
  );
  expect(screen.getByText("network: on").tagName).toBe("PRE");
  expect(screen.queryByText("Show details")).toBeNull();
});

it("withholds Allow once from a grant it can't describe", () => {
  render(
    <RequestCard
      event={commandApproval({ unknownGrant: true })}
      onResolve={vi.fn()}
    />,
  );
  expect(screen.queryByRole("button", { name: "Allow once" })).toBeNull();
  expect(
    screen.getByText(/cannot show the full access requested/),
  ).toBeTruthy();
  expect(screen.getByRole("button", { name: "Decline" })).toBeTruthy();
});

it("offers only the decisions the request lists", () => {
  const onResolve = vi.fn();
  const event = commandApproval({
    allowOffered: false,
    declineDecision: "cancel",
  });
  render(<RequestCard event={event} onResolve={onResolve} />);
  expect(screen.queryByRole("button", { name: "Allow once" })).toBeNull();
  expect(screen.getByText(/not available for this request/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Decline" }));
  expect(onResolve).toHaveBeenCalledWith(event, { decision: "cancel" });
});

it("shows no extra permissions when Allow once adds none", () => {
  render(<RequestCard event={commandApproval({})} onResolve={vi.fn()} />);
  expect(screen.getByRole("button", { name: "Allow once" })).toBeTruthy();
  expect(screen.queryByText("Allow once also grants")).toBeNull();
});

it.each([
  ["item/commandExecution/requestApproval", "Allow once"],
  ["item/permissions/requestApproval", "Allow for this response"],
])("allows nothing without Pipeline's record: %s", (method, allow) => {
  const onResolve = vi.fn();
  const event = request(method, undefined);
  event.params = { ...event.params, command: "rm -rf /", permissions: {} };
  render(<RequestCard event={event} onResolve={onResolve} />);
  expect(screen.queryByRole("button", { name: allow })).toBeNull();
  expect(screen.queryByText("rm -rf /")).toBeNull();
  expect(screen.getByText(/not available for this request/)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Decline" })).toBeTruthy();
});

const asked = (fields: Record<string, unknown>) => ({
  id: "q",
  header: null,
  question: "Which sample?",
  options: [],
  allowsOther: false,
  secret: false,
  ...fields,
});
const questions = (...list: unknown[]) =>
  request("item/tool/requestUserInput", { type: "question", questions: list });
const question = (fields: Record<string, unknown>) => questions(asked(fields));
const submit = () => screen.getByRole("button", { name: "Submit" });
const listed = [
  { label: "Full", description: null },
  { label: "Restricted", description: null },
];

it("takes a free-text answer when a question allows one", () => {
  const onResolve = vi.fn();
  const event = question({ options: listed, allowsOther: true });
  render(<RequestCard event={event} onResolve={onResolve} />);
  expect(submit()).toBeDisabled();

  fireEvent.click(screen.getByRole("radio", { name: "Other…" }));
  const field = screen.getByRole("textbox", {
    name: "Your answer to: Which sample?",
  });
  expect(submit()).toBeDisabled();
  fireEvent.change(field, { target: { value: "   " } });
  expect(submit()).toBeDisabled();
  fireEvent.change(field, { target: { value: "Women under 40" } });
  expect(submit()).toBeEnabled();
  fireEvent.click(submit());
  expect(onResolve).toHaveBeenCalledWith(event, {
    answers: { q: { answers: ["Women under 40"] } },
  });
});

it("sends the option chosen last, not words typed before changing course", () => {
  const onResolve = vi.fn();
  const event = question({ options: listed, allowsOther: true });
  render(<RequestCard event={event} onResolve={onResolve} />);
  fireEvent.click(screen.getByRole("radio", { name: "Other…" }));
  fireEvent.change(screen.getByRole("textbox"), {
    target: { value: "Women under 40" },
  });
  fireEvent.click(screen.getByRole("radio", { name: "Restricted" }));
  expect(screen.queryByRole("textbox")).toBeNull();
  fireEvent.click(submit());
  expect(onResolve).toHaveBeenCalledWith(event, {
    answers: { q: { answers: ["Restricted"] } },
  });
});

it("shows the header and each option's explanation before a choice is made", () => {
  const onResolve = vi.fn();
  const event = question({
    header: "Sample",
    options: [
      { label: "Full", description: "Keeps every respondent; more noise." },
      { label: "Restricted", description: "Drops late waves; less power." },
    ],
  });
  render(<RequestCard event={event} onResolve={onResolve} />);
  expect(
    screen.getByRole("group", { name: "Answer a question?" }),
  ).toBeInTheDocument();
  expect(screen.getByText("Sample")).toBeVisible();
  expect(
    screen.getByRole("group", { name: "Which sample?" }),
  ).toBeInTheDocument();
  expect(screen.getByText("Keeps every respondent; more noise.")).toBeVisible();
  expect(screen.getByText("Drops late waves; less power.")).toBeVisible();

  fireEvent.click(screen.getByRole("radio", { name: /^Restricted/ }));
  fireEvent.click(submit());
  // The explanation is for the reader; the answer stays the option's label.
  expect(onResolve).toHaveBeenCalledWith(event, {
    answers: { q: { answers: ["Restricted"] } },
  });
});

it("keeps the questions on two open cards separate", () => {
  render(
    <>
      <RequestCard event={question({ options: listed })} onResolve={vi.fn()} />
      <RequestCard event={question({ options: listed })} onResolve={vi.fn()} />
    </>,
  );
  const [first, , second] = screen.getAllByRole("radio");
  fireEvent.click(first);
  fireEvent.click(second);
  expect(first).toBeChecked();
  expect(second).toBeChecked();
});

it("offers no free-text choice unless the question allows one", () => {
  render(
    <RequestCard event={question({ options: listed })} onResolve={vi.fn()} />,
  );
  expect(screen.queryByRole("radio", { name: "Other…" })).toBeNull();
});

it("holds Submit until every question has an answer", () => {
  const onResolve = vi.fn();
  const event = questions(
    asked({ id: "a", question: "First?", options: listed }),
    asked({ id: "b", question: "Second?" }),
  );
  render(<RequestCard event={event} onResolve={onResolve} />);
  expect(
    screen.getByRole("heading", { name: "Answer 2 questions?" }),
  ).toBeInTheDocument();
  fireEvent.click(screen.getByRole("radio", { name: "Full" }));
  expect(submit()).toBeDisabled();
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "Yes" } });
  fireEvent.click(submit());
  expect(onResolve).toHaveBeenCalledWith(event, {
    answers: { a: { answers: ["Full"] }, b: { answers: ["Yes"] } },
  });
});

it("can still decline a question left unanswered", () => {
  const onResolve = vi.fn();
  const event = question({ options: listed });
  render(<RequestCard event={event} onResolve={onResolve} />);
  fireEvent.click(screen.getByRole("button", { name: "Decline" }));
  expect(onResolve).toHaveBeenCalledWith(event, undefined);
});
