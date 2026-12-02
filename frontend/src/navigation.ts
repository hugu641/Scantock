// Navigation entre les pages (routes dans le fragment d'URL : `#/stock`, `#/produit/12`).

/** Navigue vers une route ; recharge la page si on y est déjà. */
export function allerA(route: string): void {
  const cible = `#/${route}`;
  if (window.location.hash === cible) window.dispatchEvent(new HashChangeEvent("hashchange"));
  else window.location.hash = cible;
}

/** Retour à la page précédente (ou à une route par défaut). */
export function retour(defaut = ""): void {
  if (window.history.length > 1) window.history.back();
  else allerA(defaut);
}
