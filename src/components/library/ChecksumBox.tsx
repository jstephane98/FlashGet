import { useState } from "react";
import { ShieldCheck } from "lucide-react";
import * as api from "../../api";
import { matchesSha256 } from "../../library/checksum";
import { t } from "../../i18n";

/** Empreinte SHA-256 du fichier, à la demande, et comparaison avec celle publiée par le site. */
export function ChecksumBox({ id }: { id: string }) {
  const [sum, setSum] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [expected, setExpected] = useState("");

  const compute = async () => {
    setBusy(true);
    setError(null);
    try { setSum(await api.fileSha256(id)); } catch (e) { setError(String(e)); }
    setBusy(false);
  };

  if (sum === null) {
    return (
      <div className="flex flex-col gap-1">
        <button type="button" onClick={() => void compute()} disabled={busy}
          className="flex items-center justify-center gap-1.5 px-2 py-1.5 rounded-md text-sm border border-line bg-field text-ink hover:bg-surface disabled:opacity-50">
          <ShieldCheck size={14} />{busy ? t("lib.shaBusy") : t("lib.sha")}
        </button>
        {error ? <p role="alert" className="text-xs text-err break-words">{error}</p> : null}
      </div>
    );
  }
  const match = matchesSha256(sum, expected);
  return (
    <div className="flex flex-col gap-1.5 text-xs">
      <span className="text-ink-mute">SHA-256</span>
      <code className="font-mono text-[11px] text-ink break-all select-text">{sum}</code>
      <input type="text" value={expected} onChange={(e) => setExpected(e.target.value)} spellCheck={false}
        aria-label={t("lib.shaExpected")} placeholder={t("lib.shaExpected")}
        className="h-8 px-2 rounded-md border border-border bg-field text-ink font-mono text-[11px] outline-none focus:border-accent" />
      {expected.trim() ? (
        <p role="status" className={match ? "text-ok" : match === false ? "text-err" : "text-ink-mute"}>
          {match ? t("lib.shaOk") : match === false ? t("lib.shaBad") : t("lib.shaInvalid")}
        </p>
      ) : null}
    </div>
  );
}
