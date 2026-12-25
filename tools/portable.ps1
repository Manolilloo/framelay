# Prepara una carpeta que funciona en otro equipo sin instalar nada: target\portable\hw-overlay
# Sin administrador y sin red. No incluye el auxiliar de sensores: es opcional y necesita PawnIO.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
& "$PSScriptRoot\cargo.ps1" build --release --bins
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$out = "$root\target\portable\hw-overlay"
New-Item -ItemType Directory -Force $out | Out-Null
$files = 'target\release\hwo.exe', 'target\release\hwo-overlay.exe', 'target\release\hwo-app.exe', 'LICENCIAS-DE-TERCEROS.txt',
    'third_party\presentmon\PresentMon-2.6.1-x64.exe'
foreach ($f in $files) { Copy-Item "$root\$f" $out -Force }
Copy-Item "$PSScriptRoot\portable\*" $out -Force
Get-ChildItem $out | Select-Object Name, Length
