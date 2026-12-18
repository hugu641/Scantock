// Pastille « alerte » : reste dans un coin de l'écran tant qu'il manque du stock.
// Un clic ouvre la liste des articles en manque ; on peut la faire glisser où l'on veut
// (sa position est mémorisée) ou la masquer avec la croix.
const p = new URLSearchParams(location.search);
const n = parseInt(p.get("n") || "0", 10) || 0;
const r = parseInt(p.get("r") || "0", 10) || 0;
const bouton = document.getElementById("b");
const invoquer = (commande, args) => window.__TAURI_INTERNALS__.invoke(commande, args || {});
document.getElementById("n").textContent = n > 99 ? "99+" : String(n);
if (r > 0) bouton.classList.add("rupture");
const texte =
  r > 0
    ? `${n} article(s) en manque, dont ${r} en rupture — cliquer pour voir, glisser pour déplacer`
    : `${n} article(s) en stock bas — cliquer pour voir, glisser pour déplacer`;
bouton.title = texte;
bouton.setAttribute("aria-label", texte);

// Glisser : au-delà de quelques pixels, la fenêtre suit la souris (pas d'ouverture).
let depart = null;
let glisse = false;
bouton.addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  depart = { x: e.screenX, y: e.screenY };
  glisse = false;
});
window.addEventListener("mousemove", (e) => {
  if (!depart || glisse) return;
  if (Math.abs(e.screenX - depart.x) + Math.abs(e.screenY - depart.y) > 4) {
    glisse = true;
    document.body.classList.add("glisse");
    invoquer("glisser_pastille");
  }
});
window.addEventListener("mouseup", () => {
  depart = null;
  document.body.classList.remove("glisse");
});
bouton.addEventListener("click", () => {
  if (glisse) {
    glisse = false;
    return;
  }
  invoquer("ouvrir_principale", { route: "/manque" });
});
document.getElementById("x").addEventListener("click", (e) => {
  e.stopPropagation();
  invoquer("fermer_pastille");
});
