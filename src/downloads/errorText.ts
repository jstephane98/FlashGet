/** Première ligne d'une erreur (la cause), sans le préfixe technique du moteur. */
export function errorSummary(error: string): string {
  const first = error.split("\n", 1)[0].replace(/^media error:\s*/, "").trim();
  return first || error.trim();
}
