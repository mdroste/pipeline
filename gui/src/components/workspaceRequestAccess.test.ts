import { expect, it } from "vitest";
import { describeAccess, describeAccessText } from "./workspaceRequestAccess";

const entry = (access: string, path: unknown) => ({ access, path });

it("names each folder, pattern, and network setting a request asks for", () => {
  expect(
    describeAccess({
      fileSystem: {
        read: ["/data/survey"],
        write: ["\\\\?\\C:\\Users\\me\\out"],
        entries: [
          entry("read", { type: "glob_pattern", pattern: "**/*.csv" }),
          entry("write", {
            type: "special",
            value: { kind: "project_roots", subpath: "tables" },
          }),
          entry("deny", { type: "special", value: { kind: "root" } }),
          entry("write", { type: "special", value: { kind: "tmpdir" } }),
          entry("read", { type: "path", path: "/etc/hosts" }),
        ],
        globScanMaxDepth: 3,
      },
      network: { enabled: false },
    }),
  ).toEqual({
    lines: [
      "Read /data/survey",
      "Write to C:\\Users\\me\\out",
      "Read files matching **/*.csv",
      "Write to tables in the project folder",
      "No access to every folder on this computer",
      "Write to the temporary folder",
      "Read /etc/hosts",
      "Patterns search up to 3 folder levels deep",
      "Network: none",
    ],
    undescribed: false,
  });
});

it("reports what it can't name instead of dropping it", () => {
  expect(describeAccess({ network: { enabled: true, hosts: ["x"] } })).toEqual({
    lines: ["Network: allowed"],
    undescribed: true,
  });
  expect(
    describeAccess({
      fileSystem: {
        entries: [entry("execute", { type: "path", path: "/bin" })],
      },
    }).undescribed,
  ).toBe(true);
  expect(
    describeAccess({
      fileSystem: {
        entries: [entry("read", { type: "special", value: { kind: "new" } })],
      },
    }).undescribed,
  ).toBe(true);
  expect(describeAccess({ shell: {} }).undescribed).toBe(true);
  expect(describeAccess(["/data"]).undescribed).toBe(true);
});

it("treats an empty or missing request as asking for nothing", () => {
  expect(describeAccess(null)).toEqual({ lines: [], undescribed: false });
  expect(describeAccess({ fileSystem: null, network: null })).toEqual({
    lines: [],
    undescribed: false,
  });
  expect(describeAccessText("not json")).toBeNull();
  expect(describeAccessText('{"network":{"enabled":true}}')?.lines).toEqual([
    "Network: allowed",
  ]);
});
