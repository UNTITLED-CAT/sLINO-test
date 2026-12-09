import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
import { viteSingleFile } from "vite-plugin-singlefile";

export default defineConfig({
  plugins: [solid(), viteSingleFile()],
  build: { target: "es2022", cssMinify: false, cssCodeSplit: false, assetsInlineLimit: 100_000_000 },
});
