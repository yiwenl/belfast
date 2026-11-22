import { existsSync, readFileSync } from "node:fs";
import { hostname } from "node:os";
import basicSsl from "@vitejs/plugin-basic-ssl";
import { defineConfig } from "vite";

const stationProxy = {
  "^/kinetic-ws$": {
    target: process.env.KINETIC_WS_URL || "ws://192.168.1.135:8787",
    changeOrigin: true,
    ws: true,
    rewrite: () => "/",
  },
};

export default defineConfig(({ mode }) => {
  const lan = mode === "lan";
  const cert = new URL("./node_modules/.cache/beyond-lan/cert.pem", import.meta.url);
  const https =
    lan && existsSync(cert)
      ? { cert: readFileSync(cert), key: readFileSync(new URL("key.pem", cert)) }
      : undefined;
  return {
    base: "./",
    plugins: lan && !https ? [basicSsl({ name: "Belfast Beyond", domains: [hostname()] })] : [],
    server: { host: "localhost", port: 5188, strictPort: true, proxy: stationProxy },
    preview: {
      host: lan ? process.env.LAN_HOST || "0.0.0.0" : "localhost",
      port: lan ? 5189 : 4188,
      https,
      strictPort: true,
      proxy: stationProxy,
    },
  };
});
