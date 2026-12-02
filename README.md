# 📦 Scantock

Scantock est une application web de gestion de stock auto-hébergée, pensée pour les petits ateliers et commerces.
Scannez un code-barres ou un QR code avec la caméra de votre téléphone ou un scanner USB, ajoutez ou retirez du stock en un clic, et tous les appareils du réseau voient la mise à jour instantanément.

## ✨ Fonctionnalités
- 📱 Scan avec la caméra du téléphone (dans le navigateur, sans appli à installer)
- 🔫 Compatible avec les scanners USB 1D/2D (mode clavier)
- 🔄 Synchronisation en temps réel entre tous les appareils
- ➕➖ Entrées, sorties et inventaire avec historique complet
- ⚠️ Alertes de stock bas
- 🏷️ Génération et impression d'étiquettes QR
- 📤 Export CSV
- 🐳 Installation en une commande avec Docker

## 🚀 Installation
git clone https://github.com/hugu641/Scantock.git
cd Scantock
docker compose up -d

Puis ouvrez `https://<ip-du-serveur>:3443` sur votre téléphone ou votre PC.
