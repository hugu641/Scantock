# Active ou désactive la mise à jour automatique de Scantock (tâche planifiée Windows).
#
#   -Activer     : vérifie chaque nuit à 3 h (ou au démarrage suivant si le PC était
#                  éteint) et 10 minutes après chaque ouverture de session.
#   -Desactiver  : supprime la tâche planifiée.
#
# Appelé par activer-mise-a-jour-auto.bat et desactiver-mise-a-jour-auto.bat.

param(
    [switch]$Activer,
    [switch]$Desactiver
)

$nomTache = 'Scantock - mise a jour automatique'
$nomTacheDemande = 'Scantock - demande de mise a jour'
$script = Join-Path $PSScriptRoot 'mise-a-jour.ps1'

if ($Desactiver) {
    Unregister-ScheduledTask -TaskName $nomTache -Confirm:$false -ErrorAction SilentlyContinue
    Unregister-ScheduledTask -TaskName $nomTacheDemande -Confirm:$false -ErrorAction SilentlyContinue
    Write-Host 'Mise à jour automatique désactivée.'
    exit 0
}

if (-not $Activer) {
    Write-Host 'Précisez -Activer ou -Desactiver.'
    exit 1
}

$action = New-ScheduledTaskAction -Execute 'powershell.exe' `
    -Argument ('-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "{0}"' -f $script) `
    -WorkingDirectory (Split-Path -Parent (Split-Path -Parent $PSScriptRoot))

# Chaque nuit à 3 h, et à l'ouverture de session (Docker Desktop doit avoir démarré).
$nuit = New-ScheduledTaskTrigger -Daily -At '03:00'
$session = New-ScheduledTaskTrigger -AtLogOn -User ('{0}\{1}' -f $env:USERDOMAIN, $env:USERNAME)
$session.Delay = 'PT10M'

$reglages = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries `
    -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew `
    -ExecutionTimeLimit (New-TimeSpan -Hours 2)

# La tâche tourne dans la session de l'utilisateur, comme Docker Desktop.
$principal = New-ScheduledTaskPrincipal -UserId ('{0}\{1}' -f $env:USERDOMAIN, $env:USERNAME) `
    -LogonType Interactive -RunLevel Limited

Register-ScheduledTask -TaskName $nomTache -Action $action -Trigger @($nuit, $session) `
    -Settings $reglages -Principal $principal -Force `
    -Description 'Met à jour Scantock depuis GitHub (données sauvegardées avant chaque mise à jour).' | Out-Null

# Seconde tâche, toutes les 2 minutes : prend en charge le bouton « Mettre à jour
# maintenant » de la page Réglages (ne fait rien s'il n'y a pas de demande).
# conhost --headless : aucune fenêtre ne s'affiche.
$actionDemande = New-ScheduledTaskAction -Execute 'conhost.exe' `
    -Argument ('--headless powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "{0}" -SurDemande' -f $script) `
    -WorkingDirectory (Split-Path -Parent (Split-Path -Parent $PSScriptRoot))
$repetition = New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Minutes 2)
Register-ScheduledTask -TaskName $nomTacheDemande -Action $actionDemande -Trigger $repetition `
    -Settings $reglages -Principal $principal -Force `
    -Description 'Prend en charge le bouton « Mettre à jour maintenant » de Scantock.' | Out-Null

Write-Host 'Mise à jour automatique activée :'
Write-Host '  - chaque nuit à 3 h (ou au démarrage suivant si le PC était éteint) ;'
Write-Host "  - 10 minutes après l'ouverture de session ;"
Write-Host '  - dans les 2 minutes après un clic sur « Mettre à jour maintenant » (Réglages).'
Write-Host 'Journal : maj-auto.log dans le dossier de Scantock.'
