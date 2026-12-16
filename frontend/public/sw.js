// Service worker de Scantock : reçoit les notifications Web Push (alertes de stock)
// et les affiche même quand l'application est fermée.

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));

self.addEventListener("push", (event) => {
  let donnees = {};
  try {
    donnees = event.data ? event.data.json() : {};
  } catch {
    donnees = { titre: "Scantock", corps: event.data ? event.data.text() : "" };
  }
  const titre = donnees.titre || "Scantock";
  event.waitUntil(
    self.registration.showNotification(titre, {
      body: donnees.corps || "",
      icon: "./icons/icon-192.png",
      badge: "./icons/icon-192.png",
      tag: donnees.tag || undefined,
      renotify: !!donnees.tag,
      data: { url: donnees.url || "#/manque" },
    }),
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  const adresse = new URL(event.notification.data?.url || "#/manque", self.registration.scope).href;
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
