@echo off
rem Active la mise à jour automatique de Scantock (chaque nuit à 3 h et à l'ouverture de session).
chcp 65001 >nul
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\windows\tache-planifiee.ps1" -Activer
if errorlevel 1 (
  echo.
  echo L'activation a echoue. Faites un clic droit sur ce fichier puis
  echo "Executer en tant qu'administrateur".
)
echo.
pause
