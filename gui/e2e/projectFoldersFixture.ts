// Fake IPC data for app-full.html?folders=1: a project with its paper, code
// and data in three folders. Never touches native storage.
type Command = unknown | ((args: any) => unknown);

export function projectFoldersFixture(
  workspace: { id: string; name: string; root: string | null },
  home: any,
  commands: Record<string, Command>,
) {
  // The commands these replace, taken before they do.
  const before = { ...commands };
  const call = (name: string, args: unknown) => {
    const value = before[name];
    return typeof value === "function" ? value(args) : value;
  };
  let folders = [
    {
      id: workspace.id,
      name: "paper",
      main: true,
      root: workspace.root,
      missingRootAt: null,
      revision: 1,
      editsToReview: 0,
    },
    {
      id: "folder-code",
      name: "code",
      main: false,
      root: "/Users/researcher/GitHub/minwage-code",
      missingRootAt: null,
      revision: 1,
      editsToReview: 2,
    },
    {
      id: "folder-data",
      name: "Raw data",
      main: false,
      root: null as string | null,
      missingRootAt: null,
      revision: 1,
      editsToReview: 0,
    },
  ];
  const row = (id: string) => {
    const folder = folders.find((f) => f.id === id && !f.main);
    return folder
      ? {
          ...workspace,
          id,
          name: folder.name,
          root: folder.root,
          parentId: workspace.id,
        }
      : workspace;
  };
  const file = (path: string, size: number) => ({
    path,
    size,
    hash: "a".repeat(64),
    status: "ready",
    executable: false,
  });
  const codeHome = {
    ...home,
    settings: { ...home.settings, workspaceId: "folder-code" },
    papers: [],
    notes: [],
    tasks: [],
    checkpoints: [],
    applications: [],
    inventory: {
      id: "inventory-code",
      workspaceId: "folder-code",
      kind: "inventory",
      revision: 1,
      updatedAt: "2026-12-22T10:00:00Z",
      body: {
        rootIdentity: "code",
        files: [
          file("main.do", 900),
          file("do/tables.do", 2400),
          file("do/clean.do", 3100),
        ],
        warnings: [],
        capturedAt: "2026-12-22T10:00:00Z",
        complete: true,
      },
    },
  };
  const entry = (name: string, path: string, kind: "file" | "folder") => ({
    name,
    path,
    kind,
    size: 1200,
    modifiedMs: 1_790_000_000_000,
    ignored: false,
    executable: false,
  });
  return {
    workbench_project_folders: () => folders,
    workbench_get_workspace: ({ workspaceId }: { workspaceId: string }) =>
      row(workspaceId),
    workbench_project_home: ({ workspaceId }: { workspaceId: string }) =>
      // The shared sample runs have no command line, which Project settings shows.
      ({
        ...(workspaceId === "folder-code" ? codeHome : home),
        executions: [],
      }),
    workbench_file_list: (args: {
      request: { workspaceId: string; directory: string };
    }) =>
      args.request.workspaceId === "folder-code"
        ? {
            directory: args.request.directory,
            truncated: false,
            entries:
              args.request.directory === "do"
                ? [
                    entry("clean.do", "do/clean.do", "file"),
                    entry("tables.do", "do/tables.do", "file"),
                  ]
                : [
                    entry("do", "do", "folder"),
                    entry("main.do", "main.do", "file"),
                  ],
          }
        : call("workbench_file_list", args),
    workbench_rename_project_folder: ({ request, name }: any) => {
      folders = folders.map((f) =>
        f.id === request.folderId ? { ...f, name } : f,
      );
      return folders.find((f) => f.id === request.folderId);
    },
    workbench_remove_project_folder: ({ request }: any) => {
      folders = folders.filter((f) => f.id !== request.folderId);
      return null;
    },
    workbench_edit_folder: null,
  };
}
