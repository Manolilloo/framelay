# Compila la DLL simulada de Intel y ejecuta las pruebas de Rust contra ella.
# Uso: igcl_stub.ps1 <carpeta con igcl_api.h>   (la cabecera no se incluye en el proyecto por su licencia)
param([Parameter(Mandatory)][string]$Header)
$root = (Resolve-Path "$PSScriptRoot\..\..").Path; $out = "$root\target\out\igcl"
New-Item -ItemType Directory -Force $out | Out-Null
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$exports = 'ctlClose=stub_close','ctlEnumerateDevices=stub_devices','ctlGetDeviceProperties=stub_properties','ctlPowerTelemetryGet=stub_telemetry','ctlEnumMemoryModules=stub_modules','ctlMemoryGetState=stub_memory' | ForEach-Object { "/EXPORT:$_" }
@"
@echo off
call "$vs\VC\Auxiliary\Build\vcvars64.bat" >nul
cd /d "$out"
cl /nologo /W3 /I"$Header" /DLAYOUT "$root\tools\verify\igcl_stub.c" /Felayout.exe || exit /b 1
cl /nologo /W3 /LD /I"$Header" "$root\tools\verify\igcl_stub.c" /Feigcl_stub.dll /link $($exports -join ' ') || exit /b 1
"@ | Set-Content "$out\build.cmd" -Encoding ascii
& cmd /c "$out\build.cmd"; if ($LASTEXITCODE) { exit 1 }
$env:FRAMELAY_IGCL_LAYOUT = (& "$out\layout.exe").Trim(); $env:FRAMELAY_IGCL_STUB = "$out\igcl_stub.dll"
"Cabecera de Intel: $env:FRAMELAY_IGCL_LAYOUT"
& "$root\tools\cargo.ps1" test -p framelay-providers igcl
