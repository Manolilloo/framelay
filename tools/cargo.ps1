# Ejecuta el Cargo portátil del proyecto (.toolchains) sin tocar el PATH del sistema. Si no está, usa el instalado.
# Uso: .\tools\cargo.ps1 test --workspace
$root = Split-Path $PSScriptRoot -Parent
$portable = "$root\.toolchains\rust\bin"
$cargo = 'cargo'
if (Test-Path "$portable\cargo.exe") {
    $env:CARGO_HOME = "$root\.toolchains\cargo-home"
    $env:PATH = "$portable;$env:PATH"
    $cargo = "$portable\cargo.exe"
}
# Los programas no deben llevar dentro rutas de este equipo: contienen el nombre del usuario.
# Si varias coinciden vale la última, así que la carpeta del proyecto va al final.
$flags = "--remap-path-prefix=$root=."
if ($cargo -eq 'cargo' -and $env:USERPROFILE -notmatch ' ') { $flags = "--remap-path-prefix=$env:USERPROFILE=~ $flags" }
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $flags
& $cargo @args
exit $LASTEXITCODE
