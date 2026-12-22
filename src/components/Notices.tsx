import { useEffect, useState } from "react";
import { X } from "lucide-react";
import * as api from "../api";
import { hostOf } from "../format";
import { t } from "../i18n";

const btn = "px-2 py-0.5 rounded shrink-0";

/** Prévient si un programme livré avec FlashGet ne peut pas s'exécuter (souvent bloqué par Windows). */
export function EngineNotice() {
  const [health, setHealth] = useState<api.EngineHealth | null>(null);
  useEffect(() => {
    let alive = true;
    api.checkEngines().then((h) => { if (alive) setHealth(h); }).catch(() => {});
    return () => { alive = false; };
  }, []);
  if (!health) return null;
  const lines: string[] = [];
  if (health.ffmpeg !== "ok") lines.push(t(health.ffmpeg === "blocked" ? "eng.ffmpegBlocked" : "eng.ffmpeg"));
  if (health.deno !== "ok") lines.push(t("eng.deno"));
  if (lines.length === 0) return null;
  return (
    <div role="alert" className="flex items-start gap-2 px-3 py-2 bg-err/10 border-b border-err/40 text-sm text-err">
      <div className="flex-1">{lines.map((l) => <p key={l}>{l}</p>)}</div>
      <button className={`${btn} bg-err/20`} onClick={() => setHealth(null)} aria-label={t("window.close")}><X size={14} /></button>
    </div>
  );
}

/** Propose un lien copié dans le presse-papiers ; rien ne démarre sans un clic. */
export function ClipboardNotice({ url, onDownload, onDismiss }: { url: string; onDownload(): void; onDismiss(): void }) {
  return (
    <div role="status" className="flex items-center gap-2 px-3 py-2 bg-accent/10 border-b border-accent/40 text-sm text-accent-bright">
      <span className="flex-1 truncate" title={url}>{t("clip.found", { host: hostOf(url) })}</span>
      <button className={`${btn} bg-cta text-cta-ink font-semibold`} onClick={onDownload}>{t("clip.download")}</button>
      <button className={`${btn} bg-accent/20`} onClick={onDismiss} aria-label={t("clip.ignore")}><X size={14} /></button>
    </div>
  );
}
