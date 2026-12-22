# Télécharge les programmes embarqués dans l'installeur Windows et les place dans
# src-tauri/bin/ sous les noms attendus par Tauri (voir src-tauri/bin/README.md).
#
#   powershell -ExecutionPolicy Bypass -File scripts/windows/fetch-binaries.ps1 [-Force]
#
# ffmpeg : build gyan.dev épinglée. Ce fichier précis est accepté par le contrôle intelligent
# des applications de Windows 11 (Smart App Control) ; l'ancien ffmpeg embarqué était bloqué,
# ce qui faisait échouer toute conversion (« ffmpeg not found »). Ne changez de build qu'après
# avoir vérifié la nouvelle sur un PC où Smart App Control est actif, puis mettez à jour
# l'URL et l'empreinte ci-dessous.
#
# yt-dlp : dernière version publiée, empreinte vérifiée avec SHA2-256SUMS.
#
# Deno : version épinglée, signée par Deno Land. yt-dlp en a besoin pour YouTube.
[CmdletBinding()]
param(
  # Retélécharge même si les fichiers sont déjà présents et valides.
  [switch]$Force
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # Invoke-WebRequest est très lent avec la barre de progression.
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Triple = 'x86_64-pc-windows-msvc'
$FfmpegUrl = 'https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-full_build.zip'
$FfmpegEntry = 'ffmpeg-9.1-full_build/bin/ffmpeg.exe'
$FfmpegSha256 = '3AB4A9C404504EBFF6662D6A48661DB952F88EE7FB7D5949A711CAD7A763B2CF'

$DenoUrl = 'https://github.com/denoland/deno/releases/download/v2.9.9/deno-x86_64-pc-windows-msvc.zip'
$DenoSha256 = '0C4AF03C7512CD49FB3133539A75D4DF13359EA4DC60FBF0029C8303EC061B88'

$Root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
$BinDir = Join-Path $Root 'src-tauri\bin'
$FfmpegDest = Join-Path $BinDir "ffmpeg-$Triple.exe"
$YtdlpDest = Join-Path $BinDir "yt-dlp-$Triple.exe"
$DenoDest = Join-Path $BinDir "deno-$Triple.exe"

function Get-Sha256([string]$Path) {
  (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToUpperInvariant()
}

$Work = Join-Path ([IO.Path]::GetTempPath()) ("flashget-bin-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $Work, $BinDir | Out-Null

try {
  Write-Host '== ffmpeg (gyan.dev 9.1, empreinte épinglée)'
  if (-not $Force -and (Test-Path -LiteralPath $FfmpegDest) -and (Get-Sha256 $FfmpegDest) -eq $FfmpegSha256) {
    Write-Host 'Déjà présent et conforme.'
  } else {
    $zip = Join-Path $Work 'ffmpeg.zip'
    Invoke-WebRequest -Uri $FfmpegUrl -OutFile $zip -UseBasicParsing
    # tar (bsdtar, fourni avec Windows 10 et 11) n'extrait que ffmpeg.exe, sans décompresser
    # les ~700 Mo de l'archive.
    & "$env:SystemRoot\System32\tar.exe" -xf $zip -C $Work $FfmpegEntry
    if ($LASTEXITCODE -ne 0) { throw "Extraction de $FfmpegEntry impossible (tar a renvoyé $LASTEXITCODE)." }
    $extracted = Join-Path $Work ($FfmpegEntry -replace '/', '\')
    $actual = Get-Sha256 $extracted
    if ($actual -ne $FfmpegSha256) {
      throw "Empreinte de ffmpeg.exe inattendue : $actual (attendu $FfmpegSha256). Fichier non installé."
    }
    Copy-Item -LiteralPath $extracted -Destination $FfmpegDest -Force
    Write-Host "Installé : $FfmpegDest"
  }

  Write-Host '== Deno (2.9.9, empreinte épinglée)'
  if (-not $Force -and (Test-Path -LiteralPath $DenoDest) -and (Get-Sha256 $DenoDest) -eq $DenoSha256) {
    Write-Host 'Déjà présent et conforme.'
  } else {
    $zip = Join-Path $Work 'deno.zip'
    Invoke-WebRequest -Uri $DenoUrl -OutFile $zip -UseBasicParsing
    & "$env:SystemRoot\System32\tar.exe" -xf $zip -C $Work deno.exe
    if ($LASTEXITCODE -ne 0) { throw "Extraction de deno.exe impossible (tar a renvoyé $LASTEXITCODE)." }
    $extracted = Join-Path $Work 'deno.exe'
    $actual = Get-Sha256 $extracted
    if ($actual -ne $DenoSha256) {
      throw "Empreinte de deno.exe inattendue : $actual (attendu $DenoSha256). Fichier non installé."
    }
    Copy-Item -LiteralPath $extracted -Destination $DenoDest -Force
    Write-Host "Installé : $DenoDest"
  }

  Write-Host '== yt-dlp (dernière version, empreinte vérifiée)'
  $release = Invoke-RestMethod -Uri 'https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest' -UseBasicParsing
  $tag = $release.tag_name
  if (-not $tag) { throw 'Version de yt-dlp introuvable.' }
  Write-Host "yt-dlp $tag"
  $base = "https://github.com/yt-dlp/yt-dlp/releases/download/$tag"
  $sums = (Invoke-WebRequest -Uri "$base/SHA2-256SUMS" -UseBasicParsing).Content
  if ($sums -is [byte[]]) { $sums = [Text.Encoding]::UTF8.GetString($sums) }
  $line = ($sums -split "`n") | Where-Object { ($_ -split '\s+')[1] -eq 'yt-dlp.exe' } | Select-Object -First 1
  if (-not $line) { throw 'Empreinte de yt-dlp.exe absente de SHA2-256SUMS.' }
  $expected = ($line -split '\s+')[0].ToUpperInvariant()

  if (-not $Force -and (Test-Path -LiteralPath $YtdlpDest) -and (Get-Sha256 $YtdlpDest) -eq $expected) {
    Write-Host 'Déjà présent et conforme.'
  } else {
    $exe = Join-Path $Work 'yt-dlp.exe'
    Invoke-WebRequest -Uri "$base/yt-dlp.exe" -OutFile $exe -UseBasicParsing
    $actual = Get-Sha256 $exe
    if ($actual -ne $expected) {
      throw "Empreinte de yt-dlp.exe inattendue : $actual (attendu $expected). Fichier non installé."
    }
    Copy-Item -LiteralPath $exe -Destination $YtdlpDest -Force
    Write-Host "Installé : $YtdlpDest"
  }
} finally {
  Remove-Item -LiteralPath $Work -Recurse -Force -ErrorAction SilentlyContinue
}
