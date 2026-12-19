import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  server: { host: "localhost", port: 5194, strictPort: true },
  preview: { host: "localhost", port: 4194, strictPort: true },
});
