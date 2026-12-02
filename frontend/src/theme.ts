// Thème clair / sombre : automatique (selon le système) ou forcé.

export type Theme = "auto" | "clair" | "sombre";

const CLE = "scantock:theme";

export function themeChoisi(): Theme {
  try {
    const v = localStorage.getItem(CLE);
    return v === "clair" || v === "sombre" ? v : "auto";
  } catch {
    return "auto";
  }
}

/** Applique le thème enregistré (attribut `data-theme` sur <html>). */
export function appliquerTheme(theme: Theme = themeChoisi()): void {
  const racine = document.documentElement;
  if (theme === "auto") racine.removeAttribute("data-theme");
  else racine.setAttribute("data-theme", theme === "sombre" ? "dark" : "light");
  try {
    if (theme === "auto") localStorage.removeItem(CLE);
    else localStorage.setItem(CLE, theme);
  } catch {
    /* stockage indisponible */
  }
}
