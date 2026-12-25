# Prepara los archivos de una version en target\publicar: el instalador, el ZIP y sus huellas SHA-256.
# Necesita Inno Setup 6 y la clave de tools\firma.ps1. No publica nada: solo crea los archivos.
# Al publicarla en GitHub hay que subirlos todos, con la etiqueta v<versión>: los programas instalados
# se actualizan con framelay.json y su firma.
param([switch]$Sensores)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Falta Inno Setup 6: https://jrsoftware.org/isdl.php' }
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$out = "$root\target\publicar"
# Carpetas nuevas: que no se cuele un ajuste o un informe de una prueba anterior.
foreach ($d in $out, "$root\target\portable\Framelay") { if (Test-Path $d) { Remove-Item $d -Recurse -Force } }
& "$PSScriptRoot\portable.ps1" -Sensores:$Sensores | Out-Null
if (-not (Test-Path "$root\target\portable\Framelay\Framelay.exe")) { throw 'No se ha podido compilar' }
New-Item -ItemType Directory -Force $out | Out-Null
& $iscc /Q "/DVersion=$version" "$PSScriptRoot\instalador\framelay.iss"
if ($LASTEXITCODE) { throw 'El instalador no se ha podido crear' }
& "$env:SystemRoot\System32\tar.exe" -a -c -f "$out\Framelay-Portable.zip" -C "$root\target\portable" Framelay
if ($LASTEXITCODE) { throw 'El ZIP no se ha podido crear' }
# La ficha que miran los programas ya instalados. Sin la firma no se la creen.
function Item($name) { $f = Get-Item "$out\$name"; [ordered]@{ size = $f.Length; sha256 = (Get-FileHash $f.FullName).Hash.ToLower() } }
$json = [ordered]@{ version = $version; setup = (Item 'Framelay-Setup.exe'); zip = (Item 'Framelay-Portable.zip') } | ConvertTo-Json
[IO.File]::WriteAllText("$out\framelay.json", $json)
& "$PSScriptRoot\firma.ps1" -Archivo "$out\framelay.json"
Get-ChildItem $out -File | ForEach-Object { "$((Get-FileHash $_.FullName).Hash.ToLower())  $($_.Name)" } | Set-Content "$out\SHA256SUMS.txt" -Encoding ascii
"Framelay $version"; Get-Content "$out\SHA256SUMS.txt"
