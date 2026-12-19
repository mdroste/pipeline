// Run with a disposable Tauri development profile and the e2e feature.
// Measure in the native webview. Only the fixture iframe receives UI actions.
import assert from "node:assert/strict";
import { remote } from "webdriverio";

const port = Number(process.env.TAURI_WEBDRIVER_PORT);
assert.ok(
  port && process.env.PIPELINE_WORKBENCH_DEV_ROOT,
  "Specify the disposable development root and WebDriver port",
);
const app = await remote({
  hostname: "127.0.0.1",
  port,
  path: "/",
  capabilities: { browserName: "tauri" },
  logLevel: "error",
});

async function open(route, options = {}) {
  const { dock = "bottom", rail = "auto", ...fixture } = options;
  await app.execute(
    (route, dock, rail, fixture) => {
      localStorage.setItem("pipeline.ui.navRailMode", rail);
      localStorage.setItem("pipeline.ui.navRailWidth", "320");
      localStorage.setItem("pipeline.workspace.view.ws-minwage", "split");
      localStorage.removeItem("pipeline.project.ws-minwage.pinned");
      localStorage.setItem(
        "pipeline.workspace.assistantHeight.ws-minwage",
        "320",
      );
      localStorage.setItem("pipeline.workspace.assistantDock.ws-minwage", dock);
      const query = new URLSearchParams({ route, project: "rich", ...fixture });
      location.href = "/e2e/native-ui.html?" + query;
    },
    route,
    dock,
    rail,
    fixture,
  );
  await app.waitUntil(
    () =>
      app.execute((route) => {
        const page = document.querySelector("#fixture")?.contentDocument;
        return (
          page?.location.hash === "#" + route && page.readyState === "complete"
        );
      }, route),
    { timeout: 15000, timeoutMsg: route },
  );
}

// Do not count a rendered but covered button as accessible. A user can
// scroll only the ancestors which offer scrolling, not a clipping parent.
async function reachable(selector, { scroll = false, last = false } = {}) {
  await app.waitUntil(
    () =>
      app.execute(
        (selector, scroll, last) => {
          const page = document.querySelector("#fixture").contentDocument;
          const el = [...page.querySelectorAll(selector)].at(last ? -1 : 0);
          if (!el) return false;
          if (scroll) {
            for (let p = el.parentElement; p; p = p.parentElement) {
              if (
                /auto|scroll/.test(
                  page.defaultView.getComputedStyle(p).overflowY,
                )
              ) {
                const r = el.getBoundingClientRect();
                const parent = p.getBoundingClientRect();
                if (r.bottom > parent.bottom)
                  p.scrollTop += r.bottom - parent.bottom;
                else if (r.top < parent.top) p.scrollTop -= parent.top - r.top;
              }
            }
          }
          const r = el.getBoundingClientRect();
          const hit = page.elementFromPoint(
            r.x + r.width / 2,
            r.y + r.height / 2,
          );
          return r.width > 0 && r.height > 0 && el.contains(hit);
        },
        selector,
        scroll,
        last,
      ),
    { timeout: 10000, interval: 150, timeoutMsg: "Unreachable " + selector },
  );
}

async function click(label) {
  await app.waitUntil(
    () =>
      app.execute((label) => {
        const page = document.querySelector("#fixture").contentDocument;
        const button = [...page.querySelectorAll("button")].find(
          (b) =>
            b.offsetHeight &&
            (b.innerText.trim() === label || b.ariaLabel === label),
        );
        if (!button || button.disabled) return false;
        button.click();
        return true;
      }, label),
    { timeout: 10000, timeoutMsg: label },
  );
}

try {
  const project = (dest) =>
    "/project/ws-minwage?dest=" + dest + "&surface=project";
  await app.setWindowSize(1024, 700);
  await open(project("writing"));
  await reachable(".manuscript .cm-line:last-child", { scroll: true });
  await reachable(".manuscript .file-statusbar");

  await open(project("version-control"));
  await reachable(".vc-files .vc-file-open", { scroll: true });
  await reachable(".vc-commit button", { scroll: true, last: true });

  await open(project("documents"));
  await click("Compare");
  await reachable('[data-reader="pinned"] [data-document-scroll]', {
    scroll: true,
  });

  await open(project("overview"), { approval: "1", sources: "4" });
  await reachable(".workspace-source-more");
  await reachable(".workspace-conversation-notices button", {
    scroll: true,
    last: true,
  });
  await reachable(".workspace-send-button", { scroll: true });
  assert.ok(
    await app.execute(
      () =>
        document
          .querySelector("#fixture")
          .contentDocument.querySelector(".conversation-reading-area")
          .clientHeight > 0,
    ),
  );

  await open("/reviews/collections", { rail: "expanded" });
  await reachable("#project-name");
  await reachable('[aria-label="Report to add"] + button', { scroll: true });
  const widths = await app.execute(() => {
    const page = document.querySelector("#fixture").contentDocument;
    const details = page.querySelector("main:has(#project-name)");
    return [
      details.scrollWidth - details.clientWidth,
      ...[...page.querySelectorAll('.finding-filters [role="combobox"]')].map(
        (s) => s.clientWidth,
      ),
    ];
  });
  assert.equal(widths[0], 0, "Collection overflows horizontally");
  assert.equal(widths.length, 5);
  assert.ok(
    widths.slice(1).every((w) => w >= 160),
    "Filter text squeezed",
  );

  await open("/reviews/history", { rail: "expanded", dropboxSync: "1" });
  await click("Filters");
  await click("Compare");
  await click("More history actions");
  await click("Show Trash");
  await reachable("#report-trash");
  await reachable('.review-history-table input[type="checkbox"]', {
    scroll: true,
  });
  assert.ok(
    await app.execute(() => {
      const page = document.querySelector("#fixture").contentDocument;
      const row = page.querySelector("button.review-history-open");
      return row
        .closest(".overflow-auto")
        .contains(page.querySelector("#report-trash"));
    }),
    "History results and Trash should share a scroll area",
  );

  await open("/home", { rail: "expanded" });
  await click("See an example review");
  await click("Skip to results");
  await click("Explore freely");
  await reachable('[aria-label="Reading settings"]');
  await app.execute(() =>
    document
      .querySelector("#fixture")
      .contentDocument.querySelector('[data-review-tour="report-issues"]')
      .click(),
  );
  for (const decision of ["accept", "reject", "done"]) {
    await reachable('button[aria-label^="' + decision + ' finding:"]', {
      scroll: true,
      last: true,
    });
  }
  await click("Sources");
  await reachable(".report-table th", { scroll: true });
  assert.ok(
    await app.execute(() => {
      const page = document.querySelector("#fixture").contentDocument;
      const wrapper = page.querySelector(".report-table");
      const widths = [...wrapper.querySelectorAll("th")].map(
        (th) => th.clientWidth,
      );
      return (
        wrapper.tabIndex === 0 &&
        wrapper.scrollWidth > wrapper.clientWidth &&
        Math.min(...widths) > 90
      );
    }),
    "A narrow report table should scroll locally and retain readable columns",
  );
  console.log("Native layout checks passed.");
} finally {
  await app.deleteSession();
}
