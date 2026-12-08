@echo off
rem Met à jour Scantock maintenant (Docker sous Windows) : double-cliquez sur ce fichier.
rem Vos données (dossier data) et vos réglages (fichier .env) sont conservés.
chcp 65001 >nul
cd /d "%~dp0"
if not exist .env (
  copy .env.exemple .env >nul
  echo Fichier .env cree : ouvrez-le avec le Bloc-notes pour y mettre l'adresse IP de ce PC.
)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\windows\mise-a-jour.ps1" -Interactif
echo.
echo Journal complet : maj-auto.log
pause
