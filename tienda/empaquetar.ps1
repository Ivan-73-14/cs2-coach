# Crea el paquete MSIX para Microsoft Store. Uso: empaquetar.ps1 -Exe CS2Coach.exe -Salida CS2Coach.msix
# La Store lo firma al publicarlo. Los datos de identidad salen de Partner Center → Product identity.
param([string]$Exe, [string]$Salida, [string]$Nombre, [string]$Editor, [string]$EditorVisible, [string]$Titulo)
$ErrorActionPreference = 'Stop'
$raiz = Split-Path $PSScriptRoot
$ver = [regex]::Match((Get-Content "$raiz/app/Cargo.toml" -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
$main = Get-Content "$raiz/app/src/main.rs" -Raw
$dir = Join-Path ([IO.Path]::GetTempPath()) "msix-$([guid]::NewGuid())"
New-Item -ItemType Directory "$dir/boiler" | Out-Null
Copy-Item $Exe "$dir/CS2Coach.exe"
Copy-Item $Exe "$dir/CS2CoachInicio.exe"
Copy-Item "$PSScriptRoot/Assets" "$dir/Assets" -Recurse
Copy-Item "$raiz/LICENSE" "$dir/LICENSE.txt"

# boiler-writter: misma versión y huella que fija la app
$bv = [regex]::Match($main, 'BOILER_VER: &str = "(.+?)"').Groups[1].Value
$m = [regex]::Match($main, '\("(boiler-writter-win-.+?\.zip)", "([0-9a-f]{64})"\)')
$zip = "$dir.zip"
Invoke-WebRequest "https://github.com/akiver/boiler-writter/releases/download/v$bv/$($m.Groups[1].Value)" -OutFile $zip
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $m.Groups[2].Value) { throw 'La huella de boiler-writter no coincide' }
Expand-Archive $zip "$dir.x"
Copy-Item "$dir.x/bin/*" "$dir/boiler"
Invoke-WebRequest "https://raw.githubusercontent.com/akiver/boiler-writter/v$bv/LICENSE" -OutFile "$dir/boiler/LICENSE.txt"

$x = Get-Content "$PSScriptRoot/AppxManifest.xml" -Raw
$v = @{ NOMBRE = $Nombre; EDITOR = $Editor; EDITOR_VISIBLE = $EditorVisible; TITULO = $Titulo; VERSION = "$ver.0" }
foreach ($k in $v.Keys) { $x = $x.Replace("__${k}__", [Security.SecurityElement]::Escape($v[$k])) }
[IO.File]::WriteAllText("$dir/AppxManifest.xml", $x)

$sdk = Get-ChildItem "${env:ProgramFiles(x86)}/Windows Kits/10/bin/10.*/x64/makeappx.exe" | Sort-Object FullName | Select-Object -Last 1
& $sdk.FullName pack /o /d $dir /p $Salida
if ($LASTEXITCODE) { throw 'makeappx ha fallado' }
