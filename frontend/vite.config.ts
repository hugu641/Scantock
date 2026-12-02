import { defineConfig } from "vite";

// Configuration Vite : sortie dans `dist/`, intégrée au serveur Rust et à l'application Tauri.
export default defineConfig({
  base: "./",
  clearScreen: false,
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "es2020",
    chunkSizeWarningLimit: 800,
  },
  server: {
    port: 5173,
    strictPort: true,
    // En développement, l'API est relayée vers le serveur Rust local.
    proxy: {
      "/api": { target: "http://127.0.0.1:8080", ws: true },
    },
  },
});
