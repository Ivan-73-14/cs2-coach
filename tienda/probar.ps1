# Para Windows PowerShell 5.1 (con BOM por los acentos).
# Firma una copia del paquete con un certificado de prueba, la instala y comprueba que funciona como lo hará desde la Store.
param([string]$Paquete, [string]$Editor)
$ErrorActionPreference = 'Stop'
$copia = "$env:TEMP/prueba.msix"; Copy-Item $Paquete $copia -Force
$c = New-SelfSignedCertificate -Type Custom -Subject $Editor -KeyUsage DigitalSignature -CertStoreLocation Cert:\CurrentUser\My `
  -TextExtension '2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}'
Export-Certificate -Cert $c -FilePath "$env:TEMP/p.cer" | Out-Null
Import-Certificate -FilePath "$env:TEMP/p.cer" -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
$st = Get-ChildItem "${env:ProgramFiles(x86)}/Windows Kits/10/bin/10.*/x64/signtool.exe" | Sort-Object FullName | Select-Object -Last 1
& $st.FullName sign /fd SHA256 /sha1 $c.Thumbprint $copia
if ($LASTEXITCODE) { throw 'signtool ha fallado' }

# datos de una instalación anterior, para comprobar que se conservan
New-Item -ItemType Directory "$env:LOCALAPPDATA/CS2Coach/matches" -Force | Out-Null
'{"dpi": 777}' | Set-Content "$env:LOCALAPPDATA/CS2Coach/config.json"

Add-AppxPackage $copia
$p = Get-AppxPackage | Where-Object Publisher -eq $Editor
"Instalado: $($p.PackageFullName)"
$datos = "$env:LOCALAPPDATA/Packages/$($p.PackageFamilyName)/LocalState"

function Panel {
  foreach ($i in 1..20) {
    try { $r = Invoke-WebRequest http://127.0.0.1:47613/ -TimeoutSec 5 -UseBasicParsing; if ($r.StatusCode -eq 200) { return $r.Content } } catch {}
    Start-Sleep 2
  }
  throw 'El panel no responde'
}
Start-Process "shell:AppsFolder\$($p.PackageFamilyName)!CS2Coach"
$html = Panel
if ($html -notmatch '"tienda":true') { throw 'No es la variante de la Store' }
if ($html -notmatch '"dpi":777') { throw 'No se han traído los ajustes anteriores' }
'Panel correcto y ajustes anteriores conservados'
foreach ($i in 1..30) { if ((Get-Content "$datos/registro.txt" -Raw -Encoding UTF8 -ErrorAction Ignore) -match 'boiler-writter') { break }; Start-Sleep 2 }
Get-ChildItem $datos -Recurse | Select-Object -Expand FullName
$reg = Get-Content "$datos/registro.txt" -Raw -Encoding UTF8; $reg
# sin Steam termina con un código de error: eso ya demuestra que Windows lo ha ejecutado y ha encontrado su DLL
if ($reg -notmatch 'terminó con Some\((-?\d+)\)') { throw 'boiler-writter no se ha ejecutado' }
if ([int]$Matches[1] -lt 0) { throw "boiler-writter no arranca (código $($Matches[1]))" }
foreach ($i in 1..30) { if (Test-Path "$datos/calibracion.json") { break }; Start-Sleep 2 }
if (!(Test-Path "$datos/calibracion.json")) { throw 'No ha podido descargar la calibración' }
if (Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run -Name CS2Coach -ErrorAction Ignore) { throw 'Ha tocado el registro' }
if (Test-Path "$env:LOCALAPPDATA/CS2Coach/CS2Coach.exe") { throw 'Se ha autoinstalado' }

Get-Process CS2Coach* | Stop-Process -Force
Invoke-CommandInDesktopPackage -PackageFamilyName $p.PackageFamilyName -AppId CS2Coach -Command "$($p.InstallLocation)\CS2CoachInicio.exe"
Panel | Out-Null
'Arranque con Windows correcto'
Get-Process CS2Coach* | Stop-Process -Force
Remove-AppxPackage $p.PackageFullName
if (Test-Path $datos) { throw 'Quedan datos al desinstalar' }
'Desinstalación correcta'
