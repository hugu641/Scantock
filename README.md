# 📦 Scantock

Scantock est une application de gestion de stock open source et auto-hébergée. Scannez codes-barres et QR codes avec votre téléphone, un PC ou un scanner USB, et suivez votre stock en temps réel sur tous vos appareils, pour n'importe quel atelier, commerce ou entrepôt.

[![CI](https://github.com/hugu641/Scantock/actions/workflows/ci.yml/badge.svg)](https://github.com/hugu641/Scantock/actions/workflows/ci.yml)
![Licence MIT](https://img.shields.io/badge/licence-MIT-blue)
![Rust](https://img.shields.io/badge/Rust-Axum%20%2B%20Tauri%202-orange)

---

## Sommaire

- [Fonctionnalités](#-fonctionnalités)
- [Captures d'écran](#-captures-décran)
- [Principe de fonctionnement](#-principe-de-fonctionnement)
- [Installation](#-installation)
- [Premier lancement](#-premier-lancement)
- [Importer un stock existant](#-importer-un-stock-existant-excel-google-sheets-pdf-word-photo)
- [Postes de scan (QR permanent)](#️-postes-de-scan-qr-code-permanent)
- [Scanner USB](#-scanner-usb)
- [Configuration du serveur](#-configuration-du-serveur)
- [Sauvegarde et restauration](#-sauvegarde-et-restauration)
- [API REST](#-api-rest)
- [Compilation depuis les sources](#-compilation-depuis-les-sources)
- [Architecture du code](#-architecture-du-code)
- [Licence](#-licence)

## ✨ Fonctionnalités

- 📷 **Scan par caméra** : téléphone (application Android native ou navigateur), webcam du PC, avec bip et vibration. Seul le code placé **dans le cadre** de visée est lu : pas d'erreur quand plusieurs étiquettes sont côte à côte.
- 🔫 **Scanner USB / Bluetooth** en mode clavier : aucun réglage dans Scantock, il suffit de scanner.
- 📱 **Le téléphone comme douchette pour le PC** : sur PC, « Scanner un article » affiche un QR code ; scannez-le avec le téléphone, puis chaque article scanné par le téléphone arrive sur le PC avec un bip (sans application à installer).
- 🏷️ **Postes de scan à QR permanent** : imprimez une affiche avec un QR code qui ne change jamais et collez-la près du stock. N'importe quel téléphone la scanne, scanne l'article, puis *Ajouter* ou *Retirer* — sans PC, sans code PIN (*Réglages › Postes de scan*). Possibilité d'un **QR par catégorie** : le scanner affiche la liste des articles de la catégorie, pratique quand il y a beaucoup de variantes.
- 🎓 **Visite guidée interactive** au premier lancement de chaque nouveau compte (bouton *Tuto* pour la revoir) et **[guide d'utilisation PDF](frontend/public/guide-scantock.pdf)** à imprimer, aussi disponible dans *Réglages › À propos*.
- ⚡ **Action à chaque scan** : choisissez *Ajouter*, *Retirer* ou *Compter* (avec la quantité par scan), puis enchaînez les articles : le stock se met à jour tout seul.
- 🔄 **Temps réel** : tous les appareils voient chaque mouvement instantanément (WebSocket, reconnexion automatique).
- ➕➖ **Entrées, sorties, inventaires et transferts** entre emplacements, avec historique complet et filtrable. Une sortie ne peut jamais rendre le stock négatif.
- 🏷️ **Plusieurs codes par produit** : EAN du fabricant **et** étiquette interne `STK-000001`. **Pas de doublon** : un article ne peut pas être créé deux fois sous le même nom (majuscules, accents et espaces ignorés), même avec un autre code-barres ; Scantock propose alors d'**ajouter le nouveau code à l'article existant** (l'import fusionne de la même façon).
- 🖨️ **Étiquettes** QR code ou Code128, en planches A4 ou sur imprimante d'étiquettes (formats configurables) : tri, regroupement par catégorie ou emplacement (une page par groupe), une étiquette par unité en stock, choix des pages à imprimer.
- 🔔 **Alertes de stock bas sur les téléphones** (application gratuite ntfy) et/ou **par e-mail**, dès qu'un article passe sous son seuil.
- 📊 Tableau de bord : nombre d'articles, ruptures, stock bas, derniers mouvements (valeur du stock en option).
- 🧩 **Générique** : catégories et emplacements (créables directement depuis la fiche article), unités (pièce, m, kg, L…), champs personnalisés (fournisseur, taille, référence…), photos, suivi des prix en option.
- 👥 **Utilisateurs** avec connexion rapide par code PIN et rôles (administrateur, utilisateur, lecture seule).
- 🧠 **Import intelligent, tous formats** : **Excel, LibreOffice, CSV, Google Sheets, Word, PDF, texte… et même une photo de bon de livraison**. L'assistant comprend tout seul le tableau ; avec l'IA, il lit les documents article par article et **range chaque article dans une catégorie**.
- 🚚 **Bons de livraison** : prenez le bon en photo (ou envoyez le PDF) ; l'IA lit chaque ligne, **retrouve les articles déjà en stock** (code, référence fournisseur ou nom), propose de **créer les autres** (avec fournisseur, référence, catégorie et unité) et ignore les frais de port. Les **consignes maison pour l'IA** (*Réglages › Assistant IA*) fixent vos règles : façon de nommer les articles (ex. « Noir / Blanc » = fond noir, écriture blanche), équivalences (ex. 1,5 mm = 1,6 mm, même article). Vous vérifiez, puis tout entre en stock en un clic, avec le numéro du bon dans l'historique (*Stock › Bon de livraison*).
- 🔎 **Fiche automatique d'après la référence** : saisissez la référence exacte ou scannez le code-barres, Scantock cherche le produit (bases ouvertes, Internet, IA) et propose **nom, description, catégorie, caractéristiques et photos** à valider. La recherche sur Internet fonctionne **sans clé ni inscription** (Scantock interroge lui-même DuckDuckGo et Bing). Ajoutez vos **sources** (sites de vos fournisseurs, ex. `TP = loma.ch` pour les codes qui commencent par TP) : elles sont fouillées en premier. Si un fournisseur d'IA retire un modèle, Scantock en choisit automatiquement un autre.
- 📤 **Export Excel complet** (résumé, articles, à commander, par catégorie / emplacement, mouvements), **import / export CSV** (séparateur `;`, UTF-8 avec BOM) et **sauvegarde / restauration** en un clic ; une fenêtre indique où chaque fichier a été enregistré.
- 🌗 Interface moderne, responsive (téléphone, tablette, PC), thème clair / sombre automatique.
- 🔒 HTTPS intégré (certificat auto-signé généré au premier lancement ou certificat personnalisé), auto-hébergé : vos données restent chez vous.

## 🖼️ Captures d'écran

| Tableau de bord (mobile) | Fiche produit | Étiquettes |
| :---: | :---: | :---: |
| ![Tableau de bord](docs/captures/accueil-mobile.png) | ![Fiche produit](docs/captures/produit.png) | ![Étiquettes](docs/captures/etiquettes.png) |

| Stock (thème sombre) | Scan par caméra | Connexion par PIN |
| :---: | :---: | :---: |
| ![Stock](docs/captures/stock-sombre.png) | ![Scan](docs/captures/scan.png) | ![Connexion](docs/captures/connexion-mobile.png) |

## 🧭 Principe de fonctionnement

Plusieurs appareils partagent **le même stock en temps réel** :

```
            ┌──────────────────────────────┐
            │  Serveur Scantock            │  ← base SQLite + API + interface web
            │  (PC, Raspberry Pi, NAS,     │     HTTP :8080 / HTTPS :8443
            │   Docker, ou l'app en mode   │
            │   serveur)                   │
            └──────┬───────────┬───────────┘
                   │           │  WebSocket temps réel
      ┌────────────┘           └───────────────┐
      ▼                                        ▼
 📱 App Android (mode client)        💻 Navigateur / app Windows (mode client)
```

- Le **serveur Scantock** contient la base de données et l'API. Il sert aussi l'**interface web** : n'importe quel navigateur fonctionne sans rien installer.
- L'**application Scantock** (`.exe` Windows, Linux, APK Android) propose deux modes au premier lancement :
  1. **Mode serveur** : l'application héberge elle-même le stock et lance le serveur intégré sur le réseau local. Pratique pour un PC fixe.
  2. **Mode client** : l'application se connecte à un serveur existant (détection automatique sur le réseau, saisie de l'adresse ou **scan du QR de connexion**).

## 🚀 Installation

### Windows

1. Téléchargez `Scantock_x.y.z_x64-setup.exe` (ou le `.msi`) dans les [Releases](https://github.com/hugu641/Scantock/releases).
2. Lancez l'installateur, puis ouvrez **Scantock**.
3. Choisissez le mode (voir [Premier lancement](#-premier-lancement)).

> En mode serveur, Windows peut demander d'autoriser Scantock dans le pare-feu : acceptez pour les **réseaux privés**, sinon les autres appareils ne pourront pas se connecter.

### Android

1. Téléchargez `Scantock-vx.y.z.apk` dans les [Releases](https://github.com/hugu641/Scantock/releases) depuis le téléphone.
2. Ouvrez le fichier et autorisez l'installation depuis cette source si Android le demande.
3. Au premier lancement, choisissez **Se connecter à un serveur** puis **Scanner le QR de connexion**.

Le scan utilise la caméra native du téléphone (rapide, fonctionne sans HTTPS).

### Linux (application)

Téléchargez l'`AppImage` (à rendre exécutable : `chmod +x Scantock*.AppImage`) ou le paquet `.deb` dans les [Releases](https://github.com/hugu641/Scantock/releases).

### Serveur Linux relié à GitHub, avec mise à jour automatique (recommandé)

Une seule commande installe Git et Docker, clone ce dépôt dans `/opt/scantock`, lance Scantock (redémarrage automatique à l'allumage du PC) et active la **mise à jour automatique** : toutes les 10 minutes, Scantock vérifie s'il existe une nouvelle version sur GitHub ; si oui, il la télécharge, la compile pendant que l'ancienne tourne, sauvegarde les données puis redémarre. Si la compilation échoue, rien ne change.

```bash
curl -fsSL https://raw.githubusercontent.com/hugu641/Scantock/main/scripts/installer-linux-git.sh | sudo bash
```

Avec un écran (Scantock en plein écran au démarrage, bureau léger type XFCE) :

```bash
curl -fsSL https://raw.githubusercontent.com/hugu641/Scantock/main/scripts/installer-linux-git.sh | sudo bash -s -- --borne
```

Journal : `/opt/scantock/maj-auto.log` · Mise à jour immédiate : `sudo /opt/scantock/scripts/linux/mise-a-jour.sh` · Réglages : `/opt/scantock/.env`. Sur un vieux PC, la première compilation peut prendre près d'une heure ; les suivantes sont plus rapides.

### Serveur Linux à partir d'une version publiée (sans compilation)

**En une commande** :

```bash
curl -fsSL https://raw.githubusercontent.com/hugu641/Scantock/main/scripts/installer-linux.sh | sudo bash
```

Le script télécharge la dernière version, installe Scantock comme **service système** (démarrage automatique à l'allumage du PC, redémarrage automatique en cas de problème), ouvre le pare-feu (ufw / firewalld) et affiche l'adresse à ouvrir. Relancer la même commande **met à jour** Scantock ; ajouter `--desinstaller` le retire (données conservées dans `/var/lib/scantock`), `--purger` supprime tout.

> Le script installe la dernière version publiée dans les [Releases](https://github.com/hugu641/Scantock/releases). Tant qu'aucune version n'est publiée, utilisez Docker.

**Le serveur sert aussi de poste de scan (mode borne)** : sur un PC Linux avec écran et bureau léger (ex. Debian + XFCE), ajoutez `--borne` :

```bash
curl -fsSL https://raw.githubusercontent.com/hugu641/Scantock/main/scripts/installer-linux.sh | sudo bash -s -- --borne
```

Au démarrage du PC, la session s'ouvre toute seule et Scantock s'affiche **en plein écran** (navigateur en mode kiosque, écran toujours allumé) : il n'y a plus qu'à scanner avec la douchette USB, la webcam ou un téléphone relié. *Alt+F4* pour sortir du plein écran. Le serveur reste un service indépendant : fermer l'écran n'interrompt jamais les autres appareils. Sans `--borne`, un raccourci « Scantock » est simplement ajouté au menu.

> Pour un vieux PC (2 Go de RAM ou moins), préférez Debian avec le bureau XFCE ou LXQt plutôt qu'Ubuntu Desktop.

**Avec Docker** :

```bash
git clone https://github.com/hugu641/Scantock.git
```

```bash
cd Scantock
```

```bash
docker compose up -d
```

Puis ouvrez `http://localhost:8080` sur ce PC, ou `https://<ip-du-serveur>:8443` sur les téléphones. Les données sont dans `./data`.

**Réglages** : ne modifiez pas `docker-compose.yml` (il est mis à jour par Git). Copiez `.env.exemple` en `.env` et indiquez-y l'adresse du PC pour le QR code des téléphones (`SCANTOCK_URL_PUBLIQUE=https://192.168.1.10:8443`). Git ne touche jamais au fichier `.env`.

**Mise à jour automatique (Windows)** : double-cliquez sur `activer-mise-a-jour-auto.bat`. Toutes les 10 minutes (et à chaque ouverture de session), Scantock vérifie s'il existe une nouvelle version sur GitHub. Si oui, il la télécharge, la compile pendant que l'ancienne continue de tourner, **sauvegarde le dossier `data`** dans `sauvegardes/` (les 5 dernières sont gardées), puis redémarre sur la nouvelle version et vérifie qu'il répond. Si la compilation échoue, rien ne change (nouvel essai quelques heures plus tard). Tout est noté dans `maj-auto.log`. Pour arrêter : `desactiver-mise-a-jour-auto.bat`.

**Depuis la page** : *Réglages › Mises à jour* (administrateur) indique si une nouvelle version est disponible sur GitHub ; le bouton *Mettre à jour maintenant* la fait installer par le programme de mise à jour du PC (sous Linux immédiatement, sous Windows dans les 2 minutes), puis la page se recharge sur la nouvelle version.

**Mise à jour immédiate** : sous Windows, double-cliquez sur `mettre-a-jour.bat`. Ailleurs :

```bash
git pull && docker compose up -d --build
```

Vos données (`data/`) et vos réglages (`.env`) sont conservés.
Une image prête à l'emploi est aussi publiée sur `ghcr.io/hugu641/scantock` (amd64 et arm64).

**Avec le binaire** : téléchargez `scantock-server-…-linux-x86_64.tar.gz` (ou `arm64` pour Raspberry Pi 4/5) dans les Releases, puis :

```bash
tar xzf scantock-server-*-linux-*.tar.gz
```

```bash
./scantock-server-*/scantock-server --data-dir /var/lib/scantock
```

Au démarrage, le serveur affiche ses adresses, l'empreinte de son certificat et un **QR de connexion directement dans le terminal**.

<details>
<summary>Exemple de service systemd</summary>

```ini
# /etc/systemd/system/scantock.service
[Unit]
Description=Scantock - gestion de stock
After=network-online.target
Wants=network-online.target

[Service]
User=scantock
ExecStart=/usr/local/bin/scantock-server --data-dir /var/lib/scantock
Restart=on-failure
Environment=RUST_LOG=info

[Install]
WantedBy=multi-user.target
```

</details>

## 🏁 Premier lancement

> 📘 **Guide d'utilisation complet (PDF, 17 pages, avec captures)** : [`frontend/public/guide-scantock.pdf`](frontend/public/guide-scantock.pdf). Il est aussi servi par l'application (*Réglages › À propos › Guide d'utilisation*). Pour le régénérer après une modification de l'interface : voir [`docs/guide/generer.js`](docs/guide/generer.js).


1. **Choisissez le mode** (application uniquement) :
   - **Héberger le stock ici (mode serveur)** sur le PC principal ;
   - **Se connecter à un serveur (mode client)** sur les autres appareils.
2. **Créez le compte administrateur** : nom de l'entreprise, votre nom et un code PIN (4 à 8 chiffres).
3. **Connectez les autres appareils** : sur le serveur, ouvrez *Réglages › Connexion des appareils*. Un QR code s'affiche :
   - avec l'**appareil photo** d'un téléphone, il ouvre l'interface web dans le navigateur ;
   - avec l'**application Scantock** (*Scanner le QR de connexion*), il configure le serveur **et épingle son certificat** (l'empreinte SHA-256 est incluse dans le QR) : la connexion HTTPS est alors sécurisée sans avertissement.
   Les applications détectent aussi automatiquement les serveurs du réseau local (mDNS).
4. Ajoutez vos utilisateurs dans *Utilisateurs*, vos catégories et emplacements dans *Réglages*, puis scannez !

### Pourquoi HTTPS ? Pourquoi un avertissement ?

Les navigateurs mobiles n'autorisent la caméra que sur une connexion sécurisée. Le serveur écoute donc en **HTTP sur 8080** et en **HTTPS sur 8443** avec un certificat **auto-signé** généré au premier lancement. La première fois, le navigateur affiche un avertissement : vérifiez que l'empreinte correspond à celle affichée par le serveur, puis acceptez. Pour éviter cet avertissement, fournissez un vrai certificat (voir `SCANTOCK_TLS_CERT` ci-dessous) ou utilisez l'application.

## 🔔 Alertes de stock bas

Sur chaque article, indiquez un **seuil minimum**. Quand un mouvement fait passer le stock à ce seuil ou en dessous, une alerte est envoyée (une seule fois, jusqu'à ce que le stock remonte).

Configuration dans *Réglages › Alertes de stock bas* (administrateur) :

- **Sur les téléphones, avec ntfy** (recommandé, gratuit et open source) :
  1. cliquez sur *Créer un sujet* puis *Enregistrer* ;
  2. installez l'application **ntfy** sur chaque téléphone (Play Store / App Store / F-Droid) ;
  3. abonnez-vous au sujet (ou scannez le QR code affiché). Les alertes arrivent en notification instantanée.

  L'adresse du sujet fait office de mot de passe : gardez-la pour vous. Vous pouvez aussi utiliser votre propre serveur ntfy.
- **Par e-mail** : indiquez les destinataires et un serveur d'envoi SMTP (ex. Gmail : `smtp.gmail.com`, port 587, avec un « mot de passe d'application »).

Le bouton *Envoyer une alerte de test* vérifie la configuration.

**Sur le PC (application Scantock)** : tant qu'il manque quelque chose, une pastille avec le nombre d'articles reste affichée en haut à droite de l'écran principal. Glissez-la où vous voulez (sa place est retenue, et elle revient en haut à droite si cet écran est débranché) ; la croix × la ferme jusqu'au prochain article en manque.

## 📥 Importer un stock existant (Excel, Google Sheets, PDF, Word, photo)

*Stock › Importer* (ou *Réglages › Import / export*) accepte votre fichier **tel quel**, sans le remettre en forme :
`.xlsx`, `.xls`, `.ods`, `.csv`, ou un **lien Google Sheets** (partagé « Tous les utilisateurs disposant du lien »).

Un assistant analyse le fichier et vous montre ce qu'il a compris avant d'importer quoi que ce soit :

- il trouve la bonne **feuille** et la **ligne des titres**, même s'il y a un titre ou des lignes vides au-dessus, et saute les lignes vides, les totaux et les titres répétés ;
- il devine le **rôle de chaque colonne** (nom, code-barres, quantité, unité, catégorie, emplacement, seuil, prix, champ personnalisé…) à partir des titres en français, anglais, espagnol ou allemand (« Désignation », « Qté », « Réf. », « Famille », « SKU », « Bezeichnung »…) **et** du contenu (codes EAN valides, nombres, « 12 pcs », « 2,49 € », « Étagère A1 »…), avec un **degré de confiance** et une explication ;
- il sépare les quantités et les unités (« 24 rouleaux » → 24, rouleau) ;
- il signale les articles **nouveaux** et ceux **déjà en stock**, et propose si les quantités sont un **stock actuel** (remplacement) ou une **livraison** (ajout) d'après le titre de la colonne.

Vous corrigez un rôle d'un clic si besoin, l'aperçu se met à jour, puis vous importez. Les écarts de stock sont enregistrés dans l'historique.

> L'analyse des tableurs fonctionne **entièrement sur votre serveur, sans Internet ni service d'IA externe** : vos données restent chez vous, même sur un vieux PC.

**Documents et photos (avec l'assistant IA).** Word (`.docx`), LibreOffice Writer (`.odt`), PDF, texte, ou une **photo** d'un bon de livraison ou d'une facture : si l'assistant IA est configuré (*Réglages › Assistant IA*), il lit le document et en extrait chaque article (code, désignation, quantité, unité, catégorie, prix) dans une feuille « ✨ Lu par l'IA », que vous vérifiez dans l'aperçu habituel. Deux boutons aident aussi sur n'importe quel fichier : **✨ Faire lire par l'IA** (tableau désordonné) et **✨ Ranger par catégorie avec l'IA** (l'IA réutilise vos catégories existantes et en propose de nouvelles si besoin). Pour les photos, choisissez un modèle qui comprend les images (Google Gemini). Sans IA, les tableaux des documents Word et le texte des PDF sont tout de même analysés.

## 🏷️ Postes de scan (QR code permanent)

Pour aller vite sans passer par le PC : *Réglages › Postes de scan*, donnez un nom (« Atelier plaques », « Réserve »…) puis **Imprimer l'affiche**. Collez-la près du stock.

1. Avec l'appareil photo du téléphone (connecté au Wi-Fi), scannez le QR de l'affiche : la page s'ouvre et la caméra démarre.
2. Scannez l'article, choisissez la quantité, puis **Ajouter** ou **Retirer**.
3. **Scanner l'article suivant**, et ainsi de suite. Un article inconnu peut être créé directement depuis le téléphone (avec photo).

Le lien ne change jamais (même après un redémarrage ou une mise à jour). Les mouvements sont enregistrés au nom de l'utilisateur choisi pour le poste. **Changer le lien** désactive l'ancien QR (affiche perdue), **Supprimer** le désactive définitivement.

**QR code par catégorie** : à côté de *Imprimer l'affiche*, le bouton **QR par catégorie** imprime une planche A4 avec un QR code par catégorie. En le scannant, le téléphone affiche directement **la liste des articles de la catégorie** (avec recherche) ; touchez un article pour **Ajouter** ou **Retirer**. Pratique quand une catégorie compte beaucoup de variantes (par exemple « Jaune » en plusieurs dimensions) : un seul QR au lieu d'un par article.

> Le lien contient l'adresse du serveur : réservez-lui une **adresse IP fixe** dans votre box (bail DHCP statique). Toute personne qui possède le lien peut modifier le stock : affichez-le uniquement dans vos locaux.

## 🔫 Scanner USB

Les scanners de codes-barres USB (ou Bluetooth) se comportent comme un clavier : Scantock détecte la frappe très rapide terminée par *Entrée*, sur n'importe quelle page. Sur la page **Scanner**, le champ de saisie reste en permanence actif.

> ⚠️ **Réglez votre scanner en clavier AZERTY / French.** Par défaut, la plupart des scanners « tapent » en QWERTY : sur un PC français, `3017620422003` deviendrait `"à&é...`. Scannez le code de configuration **« French keyboard » / « AZERTY »** dans la notice de votre scanner.
> Scantock corrige automatiquement les codes purement numériques mal tapés, mais pas les codes contenant des lettres.

Vérifiez aussi que le scanner envoie bien un **suffixe Entrée (CR)** après chaque code (réglage par défaut de presque tous les modèles).

## ⚙️ Configuration du serveur

Toutes les options s'utilisent en argument ou en variable d'environnement :

| Option | Variable | Défaut | Description |
| --- | --- | --- | --- |
| `--data-dir` | `SCANTOCK_DATA_DIR` | `data` | Dossier des données (base, photos, certificat) |
| `--bind` | `SCANTOCK_BIND` | `0.0.0.0` | Adresse d'écoute |
| `--http-port` | `SCANTOCK_HTTP_PORT` | `8080` | Port HTTP |
| `--https-port` | `SCANTOCK_HTTPS_PORT` | `8443` | Port HTTPS |
| `--no-https` | `SCANTOCK_NO_HTTPS` | — | Désactive HTTPS |
| `--tls-cert` | `SCANTOCK_TLS_CERT` | — | Certificat PEM personnalisé (ex. Let's Encrypt) |
| `--tls-key` | `SCANTOCK_TLS_KEY` | — | Clé privée PEM correspondante |
| `--no-mdns` | `SCANTOCK_NO_MDNS` | — | Désactive l'annonce sur le réseau local |
| `--url-publique` | `SCANTOCK_URL_PUBLIQUE` | — | Adresse(s) affichée(s) dans le QR de connexion |
| — | `RUST_LOG` | `info` | Niveau de journalisation |

Contenu du dossier de données :

```
data/
├── scantock.db        base SQLite (mode WAL)
├── photos/            photos des produits
└── tls/               certificat auto-signé (cert.pem, key.pem)
```

## 💾 Sauvegarde et restauration

- **Automatique** : une copie de la base est faite chaque jour du lundi au vendredi dans `data/sauvegardes/`, conservée 2 semaines puis supprimée. *Réglages › Sauvegarde* affiche le dossier exact, permet de **télécharger** ou de restaurer chacune de ces copies (l'état actuel est gardé dans `avant-restauration.db`).
- **En un clic** : *Réglages › Sauvegarde › Télécharger une sauvegarde* produit un fichier `.db` cohérent (même pendant l'utilisation). *Restaurer* remplace toutes les données ; les appareils doivent ensuite se reconnecter.
- **En ligne de commande** : `curl -H "Authorization: Bearer <jeton>" https://<serveur>:8443/api/v1/backup -k -o sauvegarde.db`
- **Sauvegarde complète** : copiez le dossier `data/` (serveur arrêté), qui contient aussi les photos et le certificat.
- **Excel** : *Réglages › Import / export › Exporter tout le stock (Excel)* produit un classeur `.xlsx` : Résumé (valeur du stock, ruptures…), Articles (tous les champs, état, valeur, sorties sur 30 jours), À commander (manque, fournisseur, coût estimé), Par catégorie, Par emplacement, Mouvements des 90 derniers jours. Dans l'application PC, le fichier va dans *Téléchargements* et une fenêtre propose *Ouvrir le fichier* / *Afficher dans le dossier*.
- **CSV** : *Réglages › Import / export* exporte produits et mouvements, et importe une liste de produits (colonne obligatoire : `nom` ; reconnues : `code`, `description`, `categorie`, `emplacement`, `unite`, `quantite`, `seuil_min`, `prix_achat`, `codes_secondaires`, `champs`).

## 🔌 API REST

Préfixe `/api/v1`, JSON, messages d'erreur en français avec les codes HTTP appropriés :

```json
{ "erreur": "Stock insuffisant : 2 pièce disponible(s), 5 demandé(s)", "code": "stock_insuffisant" }
```

Authentification : `POST /connexion` avec `{"utilisateur_id": 1, "pin": "1234"}` renvoie un `jeton` à passer dans l'en-tête `Authorization: Bearer <jeton>` (ou en paramètre `?jeton=` pour le WebSocket et les téléchargements).

| Méthode | Route | Description |
| --- | --- | --- |
| `GET` | `/statut` | Informations publiques (version, utilisateurs pour l'écran de connexion) |
| `POST` | `/installation` | Création du premier administrateur |
| `POST` | `/connexion`, `/deconnexion` | Ouverture / fermeture de session |
| `GET` | `/moi` | Utilisateur connecté |
| `GET` `POST` | `/produits` | Liste (filtres `q`, `categorie_id`, `emplacement_id`, `stock_bas`, `tri`, `ordre`) / création |
| `GET` `PUT` `DELETE` | `/produits/:id` | Détail / modification / suppression |
| `GET` | `/produits/code/:code` | Recherche par code (principal ou secondaire) |
| `POST` | `/produits/:id/mouvements` | Mouvement : `{"type": "entree"｜"sortie"｜"inventaire"｜"transfert", "quantite": 2, "note": "…", "emplacement_id": 3}` |
| `POST` `DELETE` | `/produits/:id/photo` | Photo (JPEG, PNG ou WebP brut) |
| `GET` | `/mouvements` | Historique (filtres `type`, `produit_id`, `q`, `depuis`, `jusqua`, `limite`, `decalage`) |
| `GET` `POST` `PUT` `DELETE` | `/categories`, `/emplacements`, `/utilisateurs` | Référentiels et utilisateurs |
| `GET` `PUT` | `/reglages` | Réglages (nom de l'entreprise, unités, logo…) |
| `POST` | `/codes/interne` | Réserve le prochain code interne `STK-000001` |
| `GET` | `/qr/:code.svg`, `/code128/:code.svg` | Images SVG des codes |
| `GET` | `/tableau-de-bord` | Statistiques |
| `GET` | `/export.xlsx` | Classeur Excel complet (plusieurs onglets) |
| `GET` | `/export.csv`, `/export-mouvements.csv` | Exports CSV |
| `GET` | `/sauvegardes`, `/sauvegardes/{nom}` | Sauvegardes automatiques (dossier, liste, téléchargement) |
| `GET` `POST` | `/postes-scan` | Postes de scan (liens permanents, admin) ; `DELETE /postes-scan/{id}`, `POST /postes-scan/{id}/renouveler` |
| `POST` | `/import.csv` | Import CSV |
| `POST` | `/import/fichier?nom=…`, `/import/lien` | Assistant d'import : envoi d'un classeur ou d'un lien, renvoie l'analyse |
| `POST` | `/import/analyser`, `/import/appliquer` | Assistant d'import : corriger l'analyse, puis importer |
| `POST` | `/import/ia`, `/import/categories` | Assistant d'import : faire lire la feuille par l'IA, ranger les articles par catégorie |
| `POST` | `/ia/fiche` | Fiche proposée d'après une référence (bases ouvertes, Internet, IA, photos) |
| `GET` `POST` | `/backup`, `/restore` | Sauvegarde / restauration |
| `GET` | `/connexion-info` | Adresses et empreinte du certificat |
| `GET` | `/ws` | WebSocket temps réel |

Exemple :

```bash
curl -s -X POST http://localhost:8080/api/v1/produits/12/mouvements \
  -H "Authorization: Bearer $JETON" -H "Content-Type: application/json" \
  -d '{"type": "sortie", "quantite": 3, "note": "Chantier Martin"}'
```

## 🛠️ Compilation depuis les sources

Prérequis communs : [Rust](https://rustup.rs) (stable) et [Node.js](https://nodejs.org) 20 ou plus.

**Interface web + serveur** :

```bash
npm ci --prefix frontend && npm run build --prefix frontend
```

```bash
cargo run --release -p scantock-server
```

L'interface compilée (`frontend/dist`) est intégrée au binaire. Pour développer l'interface avec rechargement à chaud : `cargo run -p scantock-server` dans un terminal et `npm run dev --prefix frontend` dans un autre (http://localhost:5173, l'API est relayée vers le port 8080).

**Tests et qualité** :

```bash
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Application de bureau** (Tauri 2) — sous Linux, installez d'abord les dépendances système :

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev libsoup-3.0-dev patchelf
```

```bash
npm ci --prefix frontend && npm ci --prefix app
```

```bash
cd app && npx tauri build
```

Sous Windows, il faut les « Microsoft C++ Build Tools » et WebView2 (déjà présent sur Windows 10/11). Les installateurs sont produits dans `target/release/bundle/`.

**Application Android** : installez Android Studio (ou le SDK en ligne de commande), le **NDK** et un JDK 17, définissez `ANDROID_HOME` et `NDK_HOME`, ajoutez les cibles Rust :

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
```

```bash
cd app && npx tauri android init && npx tauri android build --apk
```

L'APK non signé est produit dans `app/src-tauri/gen/android/app/build/outputs/apk/`. Le script `scripts/signer-apk.sh` le signe (voir les secrets à configurer dans `.github/workflows/release.yml`).

**Publier une version** : poussez un tag `vX.Y.Z`. Le workflow *Release* produit tous les installateurs, les binaires serveur x86_64 / arm64, l'APK signé et l'image Docker.

## 🧱 Architecture du code

```
Scantock/
├── Cargo.toml              workspace Cargo
├── crates/core/            modèles, base SQLite (sqlx, migrations), logique de stock
├── crates/server/          serveur Axum : API, WebSocket, HTTPS, mDNS, interface intégrée
├── frontend/               interface TypeScript + Vite (web et application)
├── app/                    application Tauri 2 (src-tauri : mode serveur, mode client,
│                           requêtes HTTPS épinglées, découverte mDNS, scan natif Android)
├── Dockerfile, docker-compose.yml
└── .github/workflows/      CI (fmt, clippy, tests) et publication
```

- Les mouvements sont appliqués dans une **transaction** SQLite (verrou d'écriture pris immédiatement) : deux appareils qui scannent en même temps ne peuvent pas désynchroniser le stock.
- Les codes PIN sont hachés avec **Argon2** ; seule l'empreinte SHA-256 des jetons de session est stockée ; les tentatives de PIN sont limitées.
- L'interface n'insère jamais de données avec `innerHTML` (pas de XSS) et une politique CSP stricte est appliquée.
- Les textes de l'interface sont centralisés dans `frontend/src/i18n/fr.ts` : pour ajouter l'anglais, créez `en.ts` avec les mêmes clés.

## 📄 Licence

[MIT](LICENSE) — utilisation, modification et redistribution libres.
