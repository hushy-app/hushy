import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

// macOS has a native panel in place of the popup's page.
const pages = process.platform === "darwin" ? ["index"] : ["index", "tray"];
const page = (name: string) => fileURLToPath(new URL(`./ui/${name}.html`, import.meta.url));

export default defineConfig({
  root: "ui",
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    // The window, and the popup the tray icon opens.
    rollupOptions: { input: Object.fromEntries(pages.map((name) => [name, page(name)])) },
  },
});
