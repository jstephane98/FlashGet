/**
 * Compare une empreinte SHA-256 calculée au texte collé par l'utilisateur, qui peut contenir
 * un nom de fichier (`<empreinte>  fichier.zip`). null : aucune empreinte dans ce texte.
 */
export function matchesSha256(actual: string, pasted: string): boolean | null {
  const found = pasted.match(/(?<![0-9a-f])[0-9a-f]{64}(?![0-9a-f])/i);
  return found ? found[0].toLowerCase() === actual.toLowerCase() : null;
}
