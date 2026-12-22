import { defineConfig } from "vitest/config";

// Le `localStorage` intégré aux versions récentes de Node masque celui de jsdom.
// @ts-expect-error process is a nodejs global
const webstorage: boolean = process.allowedNodeEnvironmentFlags.has("--experimental-webstorage");

export default defineConfig({
  test: { environment: "jsdom", globals: true, execArgv: webstorage ? ["--no-experimental-webstorage"] : [] },
});
