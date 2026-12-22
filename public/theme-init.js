// Applique le thème avant le premier affichage. Fichier séparé : la CSP interdit les scripts
// écrits directement dans la page.
(function () {
  try {
    var p = localStorage.getItem("flashget.theme");
    var t = p === "light" ? "light" : p === "system" ? (window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light") : "dark";
    document.documentElement.dataset.theme = t;
    document.documentElement.style.colorScheme = t;
  } catch (e) {}
})();
