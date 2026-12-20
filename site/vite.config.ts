import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig, loadEnv, type Plugin } from "vite";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));
const page = (name: string) => here(`./${name}.html`);

/** Puts the shared pieces into every page: <!--@nav-->, <!--@footer-->, <!--@logo--> and <!--@mesh-->. */
function partials(): Plugin {
  const read = (path: string) => readFileSync(here(path), "utf8");
  const logo = read("../brand/kit/svg/lockup-horizontal-white.svg")
    .replace(/ fill="#fff" color="#fff"/, ' fill="currentColor" role="img" aria-label="hushy" class="logo"')
    .trim();
  // The four rings of the mic mesh, as the app draws them.
  const page = read("../ui/index.html");
  const mesh = /<svg class="dots"[\s\S]*?<\/svg>/.exec(page)![0];
  const slash = /<svg class="slash"[\s\S]*?<\/svg>/.exec(page)![0];
  // The wordmark of the app's title bar, for the sample window.
  const lockup = /<svg class="lockup"[\s\S]*?<\/svg>/.exec(page)![0];
  return {
    name: "hushy-partials",
    transformIndexHtml: {
      order: "pre",
      handler(html) {
        const nav = read("./partials/nav.html").replace("<!--@logo-->", logo);
        return html
          .replace("<!--@nav-->", nav)
          .replace("<!--@footer-->", read("./partials/footer.html"))
          .replaceAll("<!--@mesh-->", mesh)
          .replaceAll("<!--@slash-->", slash)
          .replaceAll("<!--@lockup-->", lockup);
      },
    },
  };
}

/** Where the site is published. Link previews need whole addresses. */
const SITE = "https://hushy.live/";

/** What apps show for a link to a page: its own title and description, and the picture with its size. */
function previews(): Plugin {
  const tag = (name: string, content: string) => ({ tag: "meta", attrs: { [name.startsWith("twitter") ? "name" : "property"]: name, content }, injectTo: "head" as const });
  return {
    name: "hushy-previews",
    transformIndexHtml(html, { path }) {
      const file = path.split("/").pop()!;
      if (file === "404.html") return;
      const title = /<title>(.*?)<\/title>/.exec(html)![1];
      const description = /<meta name="description" content="(.*?)"/.exec(html)?.[1] ?? "Hushy removes noise from your microphone. Every app hears the clean voice.";
      return [
        tag("og:site_name", "Hushy"),
        tag("og:type", "website"),
        tag("og:title", title),
        tag("og:description", description),
        tag("og:url", SITE + (file === "index.html" ? "" : file)),
        tag("og:image", `${SITE}social-preview.png`),
        tag("og:image:type", "image/png"),
        tag("og:image:width", "1280"),
        tag("og:image:height", "640"),
        tag("og:image:alt", "The Hushy logo. Microphone setup made simple. Built for Windows and macOS."),
        tag("twitter:card", "summary_large_image"),
        tag("twitter:image", `${SITE}social-preview.png`),
      ];
    },
  };
}

/**
 * Puts a content security policy in every built page: scripts, styles, fonts and sounds only from the site
 * itself, and requests only to the site and the GitHub API. GitHub Pages cannot send headers, so it is a
 * <meta> tag. The small script in <head> is allowed by its hash. Not used by the dev server, which injects
 * its own scripts and styles.
 */
function policy(): Plugin {
  // The counter server (worker/), when there is one.
  let server = "";
  return {
    name: "hushy-policy",
    apply: "build",
    enforce: "post",
    configResolved(config) {
      const url = loadEnv(config.mode, config.envDir || config.root).VITE_COUNTER_URL;
      if (url) server = ` ${new URL(url).origin}`;
    },
    transformIndexHtml: {
      order: "post",
      handler(html) {
        const hashes = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(([, code]) => `'sha256-${createHash("sha256").update(code.replace(/\r\n/g, "\n")).digest("base64")}'`);
        const rules = [
          "default-src 'none'",
          `script-src 'self' ${hashes.join(" ")}`,
          "style-src 'self'",
          "style-src-attr 'unsafe-inline'", // style="" in the markup and in the drawings
          "img-src 'self' data:",
          "font-src 'self'",
          `connect-src 'self' https://api.github.com${server}`,
          "base-uri 'none'",
          "form-action 'none'",
        ];
        return html.replace(/<meta charset="UTF-8" \/>/, (tag) => `${tag}\n    <meta http-equiv="Content-Security-Policy" content="${rules.join("; ")}" />`);
      },
    },
  };
}

export default defineConfig({
  root: here("."),
  base: "/",
  clearScreen: false,
  plugins: [partials(), previews(), policy()],
  server: { port: 1421, strictPort: true },
  build: {
    outDir: here("../dist-site"),
    emptyOutDir: true,
    rollupOptions: {
      input: { index: page("index"), privacy: page("privacy"), terms: page("terms"), licenses: page("licenses"), "404": page("404") },
    },
  },
});
