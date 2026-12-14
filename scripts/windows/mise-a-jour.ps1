# Mise à jour de Scantock (installation Docker + Git sous Windows).
#
# Utilisé par :
#   - mettre-a-jour.bat                 (mise à jour immédiate, à la demande) ;
#   - la tâche planifiée « Scantock - mise à jour automatique »
#     (créée par activer-mise-a-jour-auto.bat).
#
# Déroulement :
#   1. vérifie sur GitHub s'il existe une nouvelle version (sinon, ne fait rien) ;
#   2. compile la nouvelle version pendant que l'ancienne continue de tourner
#      (si la compilation échoue, rien ne change) ;
#   3. sauvegarde le dossier data (les 5 dernières sauvegardes sont conservées) ;
#   4. redémarre Scantock sur la nouvelle version et vérifie qu'il répond.
# Tout est noté dans maj-auto.log.
#
# Options : -Forcer (reconstruit même sans nouvelle version), -Interactif (affichage console),
#           -SurDemande (utilisé par la tâche lancée toutes les 2 min : traite le bouton
#           « Mettre à jour maintenant » de la page Réglages, et vérifie GitHub toutes les 10 min).

param(
    [switch]$Forcer,
    [switch]$Interactif,
    [switch]$SurDemande
)

$ErrorActionPreference = 'Continue'
$racine = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Set-Location -LiteralPath $racine

$journal = Join-Path $racine 'maj-auto.log'
$fichierVersion = Join-Path $racine '.version-deployee'
$dossierSauvegardes = Join-Path $racine 'sauvegardes'
$verrou = Join-Path $racine '.maj-en-cours'
$demande = Join-Path $racine 'data\.demande-maj'
$resultat = Join-Path $racine 'data\.maj-resultat'
$verification = Join-Path $racine '.derniere-verification'
$fichierEchec = Join-Path $racine '.version-echouee'
$script:dernierMessage = ''

# Tâche toutes les 2 minutes : sans demande venue de la page, ne vérifie GitHub
# que si la dernière vérification date de 10 minutes ou plus.
if ($SurDemande -and -not (Test-Path -LiteralPath $demande)) {
    $derniere = Get-Item -LiteralPath $verification -Force -ErrorAction SilentlyContinue
    if ($derniere -and ((Get-Date) - $derniere.LastWriteTime).TotalMinutes -lt 9.5) { exit 0 }
}

function Noter([string]$message) {
    $ligne = '{0}  {1}' -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $message
    Add-Content -LiteralPath $journal -Value $ligne -Encoding UTF8
    if ($Interactif) { Write-Host $message }
    $script:dernierMessage = $message
}

# Message de routine (vérification toutes les 10 min) : remonté à la page, mais écrit
# dans le journal seulement s'il diffère de la dernière ligne (pas de doublons).
function Signaler([string]$message) {
    if ($Interactif) { Write-Host $message }
    $script:dernierMessage = $message
    $derniereLigne = ''
    if (Test-Path -LiteralPath $journal) {
        $derniereLigne = [string](Get-Content -LiteralPath $journal -Encoding UTF8 -Tail 1)
    }
    if ($derniereLigne.Length -lt 21 -or $derniereLigne.Substring(21) -ne $message) {
        $ligne = '{0}  {1}' -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $message
        Add-Content -LiteralPath $journal -Value $ligne -Encoding UTF8
    }
}

function Terminer([int]$code) {
    Remove-Item -LiteralPath $verrou -Force -ErrorAction SilentlyContinue
    # Résultat lisible par la page Réglages › Mises à jour.
    if (Test-Path -LiteralPath (Join-Path $racine 'data')) {
        $version = ''
        if (Test-Path -LiteralPath $fichierVersion) {
            $version = ([string](Get-Content -LiteralPath $fichierVersion -Raw -Force)).Trim()
        }
        $json = [ordered]@{
            date    = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
            succes  = ($code -eq 0)
            message = $script:dernierMessage
            version = $version
        } | ConvertTo-Json -Compress
        [System.IO.File]::WriteAllText($resultat, $json, (New-Object System.Text.UTF8Encoding($false)))
    }
    # Le journal ne garde que les 500 dernières lignes.
    if (Test-Path -LiteralPath $journal) {
        $lignes = Get-Content -LiteralPath $journal -Encoding UTF8
        if ($lignes.Count -gt 500) {
            $lignes | Select-Object -Last 500 | Set-Content -LiteralPath $journal -Encoding UTF8
        }
    }
    exit $code
}

# Une seule mise à jour à la fois (verrou de moins de 2 heures).
$elementVerrou = Get-Item -LiteralPath $verrou -Force -ErrorAction SilentlyContinue
if ($elementVerrou -and ((Get-Date) - $elementVerrou.LastWriteTime).TotalHours -lt 2) {
    if ($Interactif) { Write-Host 'Une mise à jour est déjà en cours.' }
    exit 0
}
Set-Content -LiteralPath $verrou -Value $PID -Force
Set-Content -LiteralPath $verification -Value (Get-Date -Format 'o') -Force
# Demande venue de la page : prise en charge.
Remove-Item -LiteralPath $demande -Force -ErrorAction SilentlyContinue

# 1. Docker Desktop doit être démarré (il tourne dans la session de l'utilisateur).
docker info *> $null
if ($LASTEXITCODE -ne 0) {
    Signaler "Docker Desktop n'est pas démarré : mise à jour reportée."
    Terminer 0
}

# 2. Nouvelle version disponible ?
git fetch --quiet origin main *> $null
if ($LASTEXITCODE -ne 0) {
    Signaler 'GitHub injoignable (pas de connexion Internet ?) : mise à jour reportée.'
    Terminer 0
}
$distante = (git rev-parse origin/main).Trim()
$deployee = ''
if (Test-Path -LiteralPath $fichierVersion) {
    $deployee = ([string](Get-Content -LiteralPath $fichierVersion -Raw -Force)).Trim()
}
if ($distante -eq $deployee -and -not $Forcer) {
    Signaler ('Déjà à jour (version {0}).' -f $distante.Substring(0, 7))
    Terminer 0
}
# Une version dont la compilation a échoué n'est retentée qu'au bout de 6 heures
# (ou avec -Forcer / mettre-a-jour.bat) : inutile de recompiler toutes les 10 minutes.
$echec = Get-Item -LiteralPath $fichierEchec -Force -ErrorAction SilentlyContinue
if (-not $Forcer -and $echec -and ((Get-Date) - $echec.LastWriteTime).TotalHours -lt 6 -and
    ([string](Get-Content -LiteralPath $fichierEchec -Raw -Force)).Trim() -eq $distante) {
    Signaler ("La version {0} n'a pas pu être compilée : nouvel essai dans quelques heures (ou mettre-a-jour.bat)." -f $distante.Substring(0, 7))
    Terminer 1
}
$resume = (git log -1 --format='%s' origin/main)
Noter ('Nouvelle version {0} : {1}' -f $distante.Substring(0, 7), $resume)

# Le code local suit exactement GitHub. Les réglages (.env) et les données (data)
# ne sont pas suivis par Git : ils ne sont jamais touchés.
git reset --hard --quiet origin/main
if ($LASTEXITCODE -ne 0) {
    Noter 'Impossible de récupérer le code (git reset) : mise à jour annulée.'
    Terminer 1
}

# 3. Compilation, pendant que l'ancienne version continue de servir.
# La version compilée est inscrite dans le serveur (affichée dans Réglages).
$env:SCANTOCK_COMMIT = $distante
Noter 'Compilation de la nouvelle version (quelques minutes)...'
if ($Interactif) {
    docker compose build
} else {
    docker compose build *> $null
}
if ($LASTEXITCODE -ne 0) {
    Set-Content -LiteralPath $fichierEchec -Value $distante -Force
    Noter "ÉCHEC de la compilation : l'ancienne version reste en service. Nouvel essai à la prochaine vérification."
    Terminer 1
}

# 4. Sauvegarde des données (serveur arrêté quelques secondes pour une copie cohérente).
docker compose stop *> $null
$donnees = Join-Path $racine 'data'
if (Test-Path -LiteralPath $donnees) {
    New-Item -ItemType Directory -Force -Path $dossierSauvegardes | Out-Null
    $cible = Join-Path $dossierSauvegardes ('avant-maj-{0}' -f (Get-Date -Format 'yyyyMMdd-HHmmss'))
    Copy-Item -LiteralPath $donnees -Destination $cible -Recurse -Force
    Noter "Données sauvegardées dans $cible"
    Get-ChildItem -LiteralPath $dossierSauvegardes -Directory -Filter 'avant-maj-*' |
        Sort-Object Name -Descending | Select-Object -Skip 5 |
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
}

# 5. Redémarrage sur la nouvelle version.
docker compose up -d *> $null
if ($LASTEXITCODE -ne 0) {
    Noter 'ÉCHEC du redémarrage : relancez Docker Desktop puis mettre-a-jour.bat.'
    Terminer 1
}

# 6. Vérification : le serveur répond-il ?
$port = 8080
$env_fichier = Join-Path $racine '.env'
if (Test-Path -LiteralPath $env_fichier) {
    $ligne = Select-String -LiteralPath $env_fichier -Pattern '^\s*SCANTOCK_PORT_HTTP\s*=\s*(\d+)' | Select-Object -First 1
    if ($ligne) { $port = [int]$ligne.Matches[0].Groups[1].Value }
}
$repond = $false
for ($i = 0; $i -lt 30 -and -not $repond; $i++) {
    Start-Sleep -Seconds 2
    try {
        $r = Invoke-WebRequest -UseBasicParsing -TimeoutSec 5 -Uri ("http://localhost:{0}/api/v1/statut" -f $port)
        $repond = ($r.StatusCode -eq 200)
    } catch {
        $repond = $false
    }
}
if (-not $repond) {
    Noter "ATTENTION : Scantock ne répond pas après la mise à jour. Consultez « docker compose logs scantock »."
    Terminer 1
}

Set-Content -LiteralPath $fichierVersion -Value $distante -Force
Remove-Item -LiteralPath $fichierEchec -Force -ErrorAction SilentlyContinue
Noter ('Mise à jour terminée : Scantock tourne sur la version {0}.' -f $distante.Substring(0, 7))
Terminer 0
