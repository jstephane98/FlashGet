# Publier l'extension sur le Chrome Web Store

La publication se fait depuis le compte développeur du propriétaire (frais d'inscription uniques, voir la page de Google).

## À régler avant l'envoi

Le règlement du Chrome Web Store refuse les extensions qui aident à télécharger des contenus protégés sans autorisation, et celles qui téléchargent depuis YouTube sont habituellement rejetées. Le bouton « Télécharger la vidéo de cette page » fonctionne aujourd'hui sur YouTube : il faudra sans doute l'y désactiver dans la version du Store. Relisez le règlement en vigueur avant de décider.

## Préparer le fichier

```powershell
npm run pack:extension
```

Le fichier à déposer est `release/flashget-extension-{version}.zip`.

## Textes à coller

- **Objectif unique** : Send the browser's downloads to the FlashGet desktop app installed on the same computer.
- **Règles de confidentialité** : lien vers `PRIVACY.md` du dépôt.

| Autorisation | Justification |
|---|---|
| `downloads` | Detect a browser download, cancel it and hand it to the FlashGet app. |
| `cookies` | Let the app download files that require the user's session. Sent only to the local app. |
| `webRequest` | Detect HLS/DASH stream addresses in the current tab. Read-only, nothing is blocked. |
| `contextMenus` | "Download with FlashGet" entry on links, images, videos and audio. |
| `storage` | Save the options, the pairing token and the ignored sites. |
| `alarms` | Keep the local connection to the app alive. |
| `activeTab` | Know the current site and page when the popup is open. |
| `<all_urls>` | Downloads can come from any site. |
| `ws://127.0.0.1/*` | Talk to the FlashGet app on this computer. |

- **Code distant** : non, tout le code est dans le paquet.
- **Données** : déclarez les cookies (« authentication information ») et l'activité web (« web history »), transmises seulement à l'application locale.
- **Captures d'écran** : 1280 × 800 ; fenêtre de l'extension, page d'options et FlashGet recevant un téléchargement.
