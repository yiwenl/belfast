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

export default defineConfig(({ mode }) => ({
  base: "./",
  plugins: mode === "lan" ? [basicSsl({ name: "Belfast experiment" })] : [],
  server: { host: "localhost", port: 5188, strictPort: true, proxy: stationProxy },
  preview: {
    host: mode === "lan" ? process.env.LAN_HOST || "localhost" : "localhost",
    port: mode === "lan" ? 5189 : 4188,
    strictPort: true,
    proxy: stationProxy,
  },
}));
