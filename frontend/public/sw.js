// Service worker de Scantock : reçoit les notifications Web Push (alertes de stock)
// et les affiche même quand l'application est fermée.

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));

/** Vrai si une fenêtre Scantock est au premier plan : elle affiche déjà l'alerte elle-même. */
async function fenetreAuPremierPlan() {
  const fenetres = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  return fenetres.some((f) => f.focused && f.visibilityState === "visible");
}

self.addEventListener("push", (event) => {
  let donnees = {};
  try {
    donnees = event.data ? event.data.json() : {};
  } catch {
    donnees = { titre: "Scantock", corps: event.data ? event.data.text() : "" };
  }
  const titre = donnees.titre || "Scantock";
  event.waitUntil(
    (async () => {
      if (donnees.tag && (await fenetreAuPremierPlan())) return;
      await self.registration.showNotification(titre, {
        body: donnees.corps || "",
        icon: "./icons/icon-192.png",
        badge: "./icons/icon-192.png",
        tag: donnees.tag || undefined,
        renotify: !!donnees.tag,
        // Une rupture reste affichée jusqu'à ce qu'on la traite.
        requireInteraction: !!donnees.rupture,
        vibrate: donnees.rupture ? [200, 100, 200] : [120],
        timestamp: Date.now(),
        actions: donnees.tag
          ? [
              { action: "voir", title: "Voir l'article" },
              { action: "manque", title: "Tout ce qui manque" },
            ]
          : [],
        data: { url: donnees.url || "#/manque" },
      });
    })(),
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  const route = event.action === "manque" ? "#/manque" : event.notification.data?.url || "#/manque";
  const adresse = new URL(route, self.registration.scope).href;
  event.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then(async (fenetres) => {
      for (const f of fenetres) {
        if ("focus" in f) {
          await f.focus();
          if ("navigate" in f) {
            try {
              await f.navigate(adresse);
            } catch {
              /* page d'une autre origine : on la laisse telle quelle */
            }
          }
          return;
        }
      }
      return self.clients.openWindow(adresse);
    }),
  );
});
