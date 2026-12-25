# Prepara una carpeta que funciona en otro equipo sin instalar nada: target\portable\Framelay
# Con -Sensores incluye el lector de temperatura del procesador (antes: tools\helper.ps1). La ventana solo
# ofrece activarlo si viene.
param([switch]$Sensores)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
# Cargo compila la carpeta actual: hay que ponerse en la del proyecto.
Push-Location $root
try { & "$PSScriptRoot\cargo.ps1" build --release --bins } finally { Pop-Location }
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$out = "$root\target\portable\Framelay"
New-Item -ItemType Directory -Force $out | Out-Null
$files = 'target\release\framelay-cli.exe', 'target\release\framelay-overlay.exe', 'target\release\Framelay.exe', 'LICENCIAS-DE-TERCEROS.txt',
    'third_party\presentmon\PresentMon-2.6.1-x64.exe'
foreach ($f in $files) { Copy-Item "$root\$f" $out -Force }
Copy-Item "$root\LICENSE" "$out\LICENSE.txt" -Force
Copy-Item "$PSScriptRoot\portable\*" $out -Force
if ($Sensores) {
    New-Item -ItemType Directory -Force "$out\sensors" | Out-Null
    Copy-Item "$root\target\helper\bin\Release\net472\*" "$out\sensors" -Force
}
Get-ChildItem $out | Select-Object Name, Length
