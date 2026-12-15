import { defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "trifolae-web",
    compatibilityDate: "2026-12-08",
    domains: ["trifolae.6ca.me"],
    workersDev: false,
    assets: {
      basePath: "/app",
      htmlHandling: "force-trailing-slash",
    },
  },
});
