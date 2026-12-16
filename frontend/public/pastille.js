// Pastille « alerte » : reste affichée tant qu'il manque du stock ; un clic ouvre la liste.
document.getElementById("n").textContent = new URLSearchParams(location.search).get("n") || "";
document.getElementById("b").addEventListener("click", () => window.__TAURI_INTERNALS__.invoke("ouvrir_principale", { route: "/manque" }));
