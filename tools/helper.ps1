# Compila el auxiliar de sensores sin escribir fuera del proyecto. Requiere el SDK de .NET 10 o posterior; el resultado funciona con el .NET que trae Windows.
$root = (Resolve-Path "$PSScriptRoot\..").Path
$env:NUGET_PACKAGES = "$root\.toolchains\nuget"
$env:DOTNET_CLI_HOME = "$root\.toolchains\dotnet-home"
$env:DOTNET_CLI_TELEMETRY_OPTOUT = 1; $env:DOTNET_NOLOGO = 1; $env:DOTNET_ADD_GLOBAL_TOOLS_TO_PATH = 'false'
& dotnet build "$root\helper" -c Release -v q @args
exit $LASTEXITCODE
