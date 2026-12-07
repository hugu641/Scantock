@echo off
rem Met à jour Scantock (Docker sous Windows) : double-cliquez sur ce fichier.
rem Récupère la dernière version sur GitHub puis reconstruit et relance le serveur.
rem Vos données (dossier data) et vos réglages (fichier .env) sont conservés.
chcp 65001 >nul
cd /d "%~dp0"

echo.
echo === Mise a jour de Scantock ===
echo.

docker info >nul 2>&1
if errorlevel 1 (
  echo Docker Desktop n'est pas demarre. Lancez-le, attendez "Engine running", puis recommencez.
  pause
  exit /b 1
)

if not exist .env (
  copy .env.exemple .env >nul
  echo Fichier .env cree : ouvrez-le avec le Bloc-notes pour y mettre l'adresse IP de ce PC.
)

echo [1/2] Recuperation de la derniere version...
git fetch origin main || goto erreur
git reset --hard origin/main || goto erreur

echo [2/2] Reconstruction et redemarrage (quelques minutes la premiere fois)...
docker compose up -d --build || goto erreur

echo.
echo Scantock est a jour : http://localhost:8080
echo.
pause
exit /b 0

:erreur
echo.
echo La mise a jour a echoue (voir le message ci-dessus).
pause
exit /b 1
