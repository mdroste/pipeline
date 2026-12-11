import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { pdfAssetsPlugin } from "./pdfAssetsPlugin.ts";

// All supported desktop webviews use WOFF2, as does the offline print path.
function katexDesktopFonts(): Plugin {
  return {
    name: "katex-desktop-fonts",
    enforce: "pre",
    transform(css, id) {
      if (!id.endsWith("/katex/dist/katex.min.css")) return;
      return css.replace(
        /(url\(fonts\/([^()]+)\.woff2\) format\("woff2"\)),url\(fonts\/\2\.woff\) format\("woff"\),url\(fonts\/\2\.ttf\) format\("truetype"\)/g,
        "$1",
      );
    },
  };
}

const host = process.env.TAURI_DEV_HOST;

export default defineConfig(async () => ({
  plugins: [katexDesktopFonts(), react(), pdfAssetsPlugin()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
}));
