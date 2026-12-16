// Alerte « maison » (fenêtre native Scantock, pas une notification Windows).
const p = new URLSearchParams(location.search);
document.getElementById("t").textContent = p.get("t") || "Scantock";
document.getElementById("c").textContent = p.get("c") || "";
const invoke = (c, a) => window.__TAURI_INTERNALS__.invoke(c, a);
const fermer = () => invoke("fermer_fenetre", { etiquette: "alerte" });
document.body.addEventListener("click", async () => {
  await invoke("ouvrir_principale", { route: "/manque" });
  fermer();
});
setTimeout(fermer, 10000);
