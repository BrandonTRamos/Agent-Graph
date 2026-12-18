// Build the service-free canvas preview (desktop/preview.html) and serve it
// on loopback for headless Firefox. Shared by canvas_screenshots.mjs and
// canvas_interactions.mjs. Requires `npm --prefix desktop ci`.
import {
  createReadStream,
  existsSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

export const repo = resolve(import.meta.dirname, "..");
export const firefox = process.env.FIREFOX ?? "/usr/bin/firefox";

const types = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".svg": "image/svg+xml",
};

export async function startPreview() {
  const desktop = join(repo, "desktop");
  const work = mkdtempSync(join(tmpdir(), "canvas-preview-"));
  const dist = join(work, "dist");
  const vite = await import(
    pathToFileURL(join(desktop, "node_modules/vite/dist/node/index.js")).href
  );
  await vite.build({
    root: desktop,
    configFile: false,
    logLevel: "error",
    base: "./",
    build: {
      outDir: dist,
      emptyOutDir: true,
      rollupOptions: { input: join(desktop, "preview.html") },
    },
  });
  const server = createServer((request, response) => {
    const path = join(
      dist,
      decodeURIComponent(new URL(request.url, "http://localhost").pathname),
    );
    if (
      !path.startsWith(dist) ||
      !existsSync(path) ||
      !statSync(path).isFile()
    ) {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, {
      "content-type": types[extname(path)] ?? "application/octet-stream",
    });
    createReadStream(path).pipe(response);
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const { port } = server.address();
  // A private profile keeps an open Firefox from taking the request.
  const profile = join(work, "profile");
  mkdirSync(profile);
  return {
    url: (query) => `http://127.0.0.1:${port}/preview.html?${query}`,
    profile,
    preferences(lines) {
      writeFileSync(join(profile, "user.js"), lines.join("\n") + "\n");
    },
    close() {
      server.close();
      rmSync(work, { recursive: true, force: true });
    },
  };
}
