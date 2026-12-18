import { defineConfig } from "vite";

export default defineConfig({
  // Leave room for the rest of Vite under the Command sandbox's 256-file limit.
  build: { rollupOptions: { maxParallelFileOps: 64 } },
});
