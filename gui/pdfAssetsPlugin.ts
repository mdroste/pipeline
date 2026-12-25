import type { Plugin } from "vite";
import { readFileSync, readdirSync } from "node:fs";
import { resolve, join } from "node:path";
const groups = ["cmaps", "standard_fonts", "wasm", "images"];
/** Whether the app can ask for a pdf.js file. The reader runs no scripts found in
 *  a PDF, and draws annotation icons but none of pdf.js's own controls. */
export const shipsPdfAsset = (group: string, name: string): boolean => {
  if (group === "wasm") return !name.startsWith("quickjs-eval.");
  if (group === "images") return name.startsWith("annotation-");
  return true;
};
export function pdfAssetsPlugin(): Plugin {
  const root = resolve(import.meta.dirname, "node_modules/pdfjs-dist");
  const assetRoot = (group: string) =>
    join(root, group === "images" ? "web/images" : group);
  return {
    name: "pipeline-pdf-assets",
    configureServer(server) {
      server.middlewares.use("/pdf-assets", (req, res, next) => {
        const match = /^\/([a-z_]+)\/([\w.-]+)$/.exec(
          (req.url ?? "").split("?")[0],
        );
        if (!match || !groups.includes(match[1])) return next();
        try {
          if (!shipsPdfAsset(match[1], match[2]))
            throw new Error("Not a file the app asks for");
          const bytes = readFileSync(join(assetRoot(match[1]), match[2]));
          res.setHeader(
            "Content-Type",
            match[2].endsWith(".wasm")
              ? "application/wasm"
              : "application/octet-stream",
          );
          res.end(bytes);
        } catch {
          res.statusCode = 404;
          res.end("PDF asset unavailable");
        }
      });
    },
    generateBundle() {
      for (const group of groups)
        for (const name of readdirSync(assetRoot(group), {
          withFileTypes: true,
        })) {
          if (name.isFile() && shipsPdfAsset(group, name.name))
            this.emitFile({
              type: "asset",
              fileName: `pdf-assets/${group}/${name.name}`,
              source: readFileSync(join(assetRoot(group), name.name)),
            });
        }
    },
  };
}
