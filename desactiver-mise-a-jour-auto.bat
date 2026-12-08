@echo off
rem Désactive la mise à jour automatique de Scantock.
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\windows\tache-planifiee.ps1" -Desactiver
echo.
pause
