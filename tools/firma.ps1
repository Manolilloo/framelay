# Firma de las versiones. La clave privada vive fuera del proyecto y nunca se sube:
#   %USERPROFILE%\.framelay\firma.key  (haz una copia: sin ella no se pueden publicar actualizaciones)
# Uso:  firma.ps1 -Crear            crea la clave si no existe y escribe la parte pública
#       firma.ps1 -Archivo RUTA     deja la firma en RUTA.sig
param([switch]$Crear, [string]$Archivo)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Core
$file = "$env:USERPROFILE\.framelay\firma.key"
$blob = [Security.Cryptography.CngKeyBlobFormat]
if ($Crear -and -not (Test-Path $file)) {
    New-Item -ItemType Directory -Force (Split-Path $file) | Out-Null
    $p = New-Object Security.Cryptography.CngKeyCreationParameters
    $p.ExportPolicy = 'AllowPlaintextExport'
    $new = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, $null, $p)
    [IO.File]::WriteAllText($file, [Convert]::ToBase64String($new.Export($blob::EccPrivateBlob)))
    & icacls.exe $file /inheritance:r /grant:r "$([Security.Principal.WindowsIdentity]::GetCurrent().User.Value | ForEach-Object { "*$_" }):F" | Out-Null
}
if (-not (Test-Path $file)) { throw "Falta la clave de firma: $file" }
$key = [Security.Cryptography.CngKey]::Import([Convert]::FromBase64String([IO.File]::ReadAllText($file)), $blob::EccPrivateBlob)
if ($Crear) { ($key.Export($blob::EccPublicBlob)[8..71] | ForEach-Object { '{0:x2}' -f $_ }) -join '' }
if ($Archivo) {
    $dsa = New-Object Security.Cryptography.ECDsaCng $key
    $dsa.HashAlgorithm = [Security.Cryptography.CngAlgorithm]::Sha256
    [IO.File]::WriteAllBytes("$Archivo.sig", $dsa.SignData([IO.File]::ReadAllBytes($Archivo)))
}
