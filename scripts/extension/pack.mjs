// Prépare le fichier .zip de l'extension à déposer sur le Chrome Web Store :
//   npm run pack:extension
// Contient exactement les fichiers fournis avec l'application (`bundle.resources`).
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const conf = JSON.parse(readFileSync(join(root, "src-tauri", "tauri.conf.json"), "utf8"));
const { version } = JSON.parse(readFileSync(join(root, "extension", "manifest.json"), "utf8"));
const out = join(root, "release", `flashget-extension-${version}.zip`);

const stage = mkdtempSync(join(tmpdir(), "flashget-ext-"));
try {
  for (const [src, dest] of Object.entries(conf.bundle.resources)) {
    const to = join(stage, dest.replace(/^extension\//, ""));
    mkdirSync(dirname(to), { recursive: true });
    cpSync(join(root, "src-tauri", src), to);
  }
  mkdirSync(dirname(out), { recursive: true });
  rmSync(out, { force: true });
  // Windows fournit bsdtar, qui sait écrire un .zip ; ailleurs, la commande zip.
  const [cmd, args] = process.platform === "win32"
    ? [join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe"), ["-a", "-c", "-f", out, "*"]]
    : ["zip", ["-q", "-r", out, "."]];
  const r = spawnSync(cmd, args, { cwd: stage, stdio: "inherit" });
  if (r.status !== 0) throw new Error(`Création du .zip impossible (${r.error?.message ?? `code ${r.status}`}).`);
  console.log(`Prêt : ${out}`);
} finally {
  rmSync(stage, { recursive: true, force: true });
}
