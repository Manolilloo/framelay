# Prepara los archivos de una version en target\publicar: el instalador, el ZIP y sus huellas SHA-256.
# Necesita Inno Setup 6. No publica nada: solo crea los archivos.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Falta Inno Setup 6: https://jrsoftware.org/isdl.php' }
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$out = "$root\target\publicar"
# Carpetas nuevas: que no se cuele un ajuste o un informe de una prueba anterior.
foreach ($d in $out, "$root\target\portable\Framelay") { if (Test-Path $d) { Remove-Item $d -Recurse -Force } }
& "$PSScriptRoot\portable.ps1" | Out-Null
if (-not (Test-Path "$root\target\portable\Framelay\Framelay.exe")) { throw 'No se ha podido compilar' }
New-Item -ItemType Directory -Force $out | Out-Null
& $iscc /Q "/DVersion=$version" "$PSScriptRoot\instalador\framelay.iss"
if ($LASTEXITCODE) { throw 'El instalador no se ha podido crear' }
& "$env:SystemRoot\System32\tar.exe" -a -c -f "$out\Framelay-Portable.zip" -C "$root\target\portable" Framelay
if ($LASTEXITCODE) { throw 'El ZIP no se ha podido crear' }
Get-ChildItem $out -File | ForEach-Object { "$((Get-FileHash $_.FullName).Hash.ToLower())  $($_.Name)" } | Set-Content "$out\SHA256SUMS.txt" -Encoding ascii
"Framelay $version"; Get-Content "$out\SHA256SUMS.txt"
