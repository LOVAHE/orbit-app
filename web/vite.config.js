import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const bootSource = () => readFileSync("../design/kit/accent.js", "utf8") + "\n" + readFileSync("boot/boot.js", "utf8");

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) walk(p, out);
    else out.push(p);
  }
  return out;
}

function lazyLand() {
  return {
    name: "orbit-land",
    transform(code, id) {
      if (!id.replace(/\\/g, "/").endsWith("design/vendor/land.js")) return null;
      const json = JSON.stringify(JSON.parse(code.slice(code.indexOf("{"), code.lastIndexOf("}") + 1)));
      return {
        code: `const text = ${JSON.stringify(json)};\nObject.defineProperty(window, "LAND", { configurable: true, get() { const value = JSON.parse(text); Object.defineProperty(window, "LAND", { value }); return value; } });\n`,
        map: null,
      };
    },
  };
}

function shell() {
  let ref = null;
  let boot = "boot.js";
  let dir = "";
  return {
    name: "orbit-shell",
    configResolved(c) {
      dir = join(c.root, c.build.outDir);
    },
    configureServer(server) {
      server.middlewares.use("/boot.js", (req, res) => {
        res.setHeader("content-type", "text/javascript");
        res.end(bootSource());
      });
    },
    buildStart() {
      if (this.meta.watchMode) return;
      ref = this.emitFile({ type: "asset", name: "boot.js", source: bootSource() });
    },
    generateBundle: {
      order: "pre",
      handler() {
        if (ref) boot = this.getFileName(ref);
      },
    },
    transformIndexHtml: {
      order: "post",
      handler(html, ctx) {
        if (/404\.html$/.test(ctx.filename)) return html;
        const fonts = Object.keys(ctx.bundle || {}).filter(f => /jbm-var-[^/]*\.woff2$/.test(f));
        return [
          ...fonts.map(f => ({ tag: "link", attrs: { rel: "preload", as: "font", type: "font/woff2", crossorigin: true, href: "/app/" + f }, injectTo: "head" })),
          { tag: "script", attrs: { src: "/app/" + boot }, injectTo: "body-prepend" },
        ];
      },
    },
    closeBundle() {
      if (!ref) return;
      for (const f of walk(dir)) {
        if (!/\.(js|css|html|svg|json)$/.test(f)) continue;
        const raw = readFileSync(f);
        writeFileSync(f + ".br", brotliCompressSync(raw, { params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_SIZE_HINT]: raw.length } }));
        writeFileSync(f + ".gz", gzipSync(raw, { level: 9 }));
      }
    },
  };
}

export default defineConfig(({ mode }) => {
  const local = mode === "app" || !existsSync(new URL("./src/hosted/index.js", import.meta.url));
  return {
    base: "/app/",
    publicDir: false,
    resolve: { alias: [{ find: /^#mode$/, replacement: fileURLToPath(new URL(local ? "./src/local/index.js" : "./src/hosted/index.js", import.meta.url)) }] },
    plugins: [svelte(), lazyLand(), shell()],
    build: { outDir: local ? "dist-local/app" : "dist/app", emptyOutDir: true, target: "es2022", assetsInlineLimit: 0, modulePreload: { polyfill: false }, rollupOptions: { input: { index: "index.html", 404: "404.html" } } },
    server: { proxy: { "/api": { target: "http://127.0.0.1:4781", ws: true } } },
  };
});
