// Pastille « alerte » : reste dans le coin de l'écran tant qu'il manque du stock.
// Un clic ouvre la liste des articles en manque.
const p = new URLSearchParams(location.search);
const n = parseInt(p.get("n") || "0", 10) || 0;
const r = parseInt(p.get("r") || "0", 10) || 0;
const bouton = document.getElementById("b");
document.getElementById("n").textContent = n > 99 ? "99+" : String(n);
if (r > 0) bouton.classList.add("rupture");
const texte =
  r > 0
    ? `${n} article(s) en manque, dont ${r} en rupture — cliquer pour voir`
    : `${n} article(s) en stock bas — cliquer pour voir`;
bouton.title = texte;
bouton.setAttribute("aria-label", texte);
bouton.addEventListener("click", () => window.__TAURI_INTERNALS__.invoke("ouvrir_principale", { route: "/manque" }));
