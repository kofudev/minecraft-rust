# Prépare les archives d'une version publiée de Ferrocube (Windows + serveur Linux).
# Usage (racine du dépôt, Docker Desktop lancé pour le serveur Linux) :
#   powershell -NoProfile -ExecutionPolicy Bypass -File deploy/release/build-release.ps1 [-Jobs 2] [-SkipLinux]
# Produit dans dist/ :
#   Ferrocube-Setup.exe                 installateur Windows (Inno Setup 6), raccourci « Ferrocube » vers le launcher
#   Ferrocube-windows-x64.zip           version portable : jeu + launcher + serveur Windows, LISEZMOI, licences
#   ferrocube-server-linux-x64.tar.gz   serveur dédié Linux (glibc de Debian 12 ou plus récente)
#   SHA256SUMS.txt
# Aucune ressource Mojang : les textures, sons et modèles sont générés ou embarqués depuis le dépôt.
param(
    [int]$Jobs = 2,
    [switch]$SkipLinux
)
$ErrorActionPreference = 'Stop'
# tar de Windows (bsdtar) : celui de Git Bash, s'il passe avant dans le PATH, lit « C: » comme un hôte distant.
$tarExe = Join-Path $env:SystemRoot 'System32/tar.exe'
$root = (git rev-parse --show-toplevel)
Set-Location $root
if (git status --porcelain) { throw "Le dépôt a des modifications non commitées : la version doit venir d'un commit." }
$commit = (git rev-parse --short HEAD)
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$dist = Join-Path $root 'dist'
$stage = Join-Path $dist 'Ferrocube'
Remove-Item -Recurse -Force $dist -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null

Write-Host "Ferrocube $version ($commit) : compilation Windows (release)"
cargo build --release --locked -j $Jobs -p voxel-client -p ferrocube-launcher -p voxel-server
if ($LASTEXITCODE -ne 0) { throw 'cargo build a échoué' }
foreach ($exe in 'ferrocube.exe', 'ferrocube-launcher.exe', 'ferrocube-server.exe') {
    Copy-Item "target/release/$exe" $stage
}
Copy-Item deploy/release/LISEZMOI.txt $stage
Copy-Item LICENSE-MIT $stage
Add-Content -Path (Join-Path $stage 'LISEZMOI.txt') -Value "`r`nVersion $version, commit $commit."

# Licences des bibliothèques Rust incluses (nom, version, licence, dépôt), d'après cargo metadata.
$meta = cargo metadata --format-version 1 --locked | ConvertFrom-Json
$ours = @('voxel-core', 'voxel-world', 'voxel-game', 'voxel-net', 'voxel-server', 'voxel-assets', 'voxel-client', 'ferrocube-launcher')
$lines = @('Bibliothèques tierces incluses dans Ferrocube (crates Rust), avec leur licence.', 'Textes complets : dépôt de chaque bibliothèque.', '')
foreach ($p in ($meta.packages | Where-Object { $ours -notcontains $_.name } | Sort-Object name, version)) {
    $lines += "{0} {1} : {2} ({3})" -f $p.name, $p.version, $p.license, $p.repository
}
$lines | Set-Content -Encoding utf8 (Join-Path $stage 'BIBLIOTHEQUES-TIERCES.txt')

Compress-Archive -Path $stage -DestinationPath (Join-Path $dist 'Ferrocube-windows-x64.zip') -CompressionLevel Optimal

# Installateur Windows (Inno Setup 6 : Program Files ou installation par utilisateur).
$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if ($iscc) {
    & $iscc /Q "/DAppVersion=$version" deploy/release/ferrocube.iss
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup a échoué' }
} else {
    Write-Warning 'Inno Setup 6 introuvable : pas d''installateur (Ferrocube-Setup.exe).'
}

if (-not $SkipLinux) {
    Write-Host 'Serveur Linux : compilation sous Docker (Debian 12)'
    $tag = "ferrocube-server:$commit"
    # Contexte = sources du commit seulement (pas target/ ni dist/). Pas de tube vers docker : Windows
    # PowerShell 5 transforme un flux binaire en texte.
    $ctx = Join-Path $dist 'contexte'
    New-Item -ItemType Directory -Force $ctx | Out-Null
    git archive --format=tar -o (Join-Path $dist 'sources.tar') HEAD
    & $tarExe -xf (Join-Path $dist 'sources.tar') -C $ctx
    if ($LASTEXITCODE -ne 0) { throw 'extraction des sources impossible' }
    docker build -f (Join-Path $ctx 'deploy/docker/Dockerfile') --build-arg JOBS=$Jobs -t $tag $ctx
    if ($LASTEXITCODE -ne 0) { throw 'docker build a échoué' }
    Remove-Item -Recurse -Force $ctx, (Join-Path $dist 'sources.tar')
    $lin = Join-Path $dist 'linux'
    New-Item -ItemType Directory -Force $lin | Out-Null
    docker rm -f fc-release-extract 2>$null | Out-Null
    docker create --name fc-release-extract $tag | Out-Null
    docker cp fc-release-extract:/usr/local/bin/ferrocube-server (Join-Path $lin 'ferrocube-server')
    docker rm fc-release-extract | Out-Null
    Copy-Item LICENSE-MIT $lin
    Copy-Item (Join-Path $stage 'BIBLIOTHEQUES-TIERCES.txt') $lin
    & $tarExe -czf (Join-Path $dist 'ferrocube-server-linux-x64.tar.gz') -C $lin ferrocube-server LICENSE-MIT BIBLIOTHEQUES-TIERCES.txt
    if ($LASTEXITCODE -ne 0) { throw 'tar a échoué' }
}

Get-ChildItem $dist -File | ForEach-Object {
    "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name
} | Set-Content -Encoding ascii (Join-Path $dist 'SHA256SUMS.txt')
Get-ChildItem $dist -File | Format-Table Name, Length
