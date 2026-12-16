# Builds the Windows release files from compiled binaries:
#   <Name>-<version>-windows-<arch>-setup.exe   installer (Inno Setup)
#   <Name>-<version>-windows-<arch>-portable.zip unzip and run
#
# Usage: package-windows.ps1 -Version 1.2.3 -Arch x86_64|aarch64 `
#          -BinDir target\release -Pdfium pdfium -Out dist
#
# Signing: when WINDOWS_CERT_PFX (path to a .pfx) and WINDOWS_CERT_PASSWORD
# are set, the programs and the installer are signed with signtool and
# timestamped. Without them the files are unsigned and SmartScreen warns on
# first run.
param(
  [Parameter(Mandatory)][string]$Version,
  [Parameter(Mandatory)][ValidateSet("x86_64", "aarch64")][string]$Arch,
  [Parameter(Mandatory)][string]$BinDir,
  [Parameter(Mandatory)][string]$Pdfium,
  [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")

# Read packaging/product.env
$P = @{}
foreach ($line in Get-Content (Join-Path $Root "packaging\product.env")) {
  if ($line -match '^\s*#' -or $line -notmatch '=') { continue }
  $k, $v = $line -split '=', 2
  $P[$k.Trim()] = $v.Trim()
}
$Name = $P.PRODUCT_NAME
$FileName = $Name -replace ' ', ''
$AppExe = "$($P.APP_BIN).exe"
$CliExe = "$($P.CLI_BIN).exe"

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$Work = Join-Path ([System.IO.Path]::GetTempPath()) ("pkg-" + [guid]::NewGuid())
$Stage = Join-Path $Work "$FileName-$Version-windows-$Arch"
New-Item -ItemType Directory -Force -Path $Stage, (Join-Path $Stage "licences\pdfium") | Out-Null

Copy-Item (Join-Path $BinDir $AppExe) $Stage
Copy-Item (Join-Path $BinDir $CliExe) $Stage
Copy-Item (Join-Path $Pdfium "bin\pdfium.dll") $Stage
foreach ($f in "LICENSE", "LICENSE-MIT", "LICENSE-APACHE", "README.md", "TERMS.md") {
  $src = Join-Path $Root $f
  if (Test-Path $src) { Copy-Item $src (Join-Path $Stage "licences") }
}
if (Test-Path (Join-Path $Pdfium "LICENSE")) { Copy-Item (Join-Path $Pdfium "LICENSE") (Join-Path $Stage "licences\pdfium") }
if (Test-Path (Join-Path $Pdfium "licenses")) { Copy-Item -Recurse (Join-Path $Pdfium "licenses") (Join-Path $Stage "licences\pdfium") }

function Find-SignTool {
  $kits = "${env:ProgramFiles(x86)}\Windows Kits\10\bin"
  $hostArch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x64" }
  Get-ChildItem -Path $kits -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match "\\$hostArch\\" } | Sort-Object FullName -Descending |
    Select-Object -First 1 -ExpandProperty FullName
}
$Sign = $env:WINDOWS_CERT_PFX -and (Test-Path $env:WINDOWS_CERT_PFX)
function Sign-File($path) {
  if (-not $Sign) { return }
  $tool = Find-SignTool
  & $tool sign /f $env:WINDOWS_CERT_PFX /p $env:WINDOWS_CERT_PASSWORD /fd SHA256 `
    /tr http://timestamp.digicert.com /td SHA256 /d $Name $path
  if ($LASTEXITCODE -ne 0) { throw "signtool failed on $path" }
}
Sign-File (Join-Path $Stage $AppExe)
Sign-File (Join-Path $Stage $CliExe)

# Portable zip
$Zip = Join-Path $Out "$FileName-$Version-windows-$Arch-portable.zip"
if (Test-Path $Zip) { Remove-Item $Zip }
Compress-Archive -Path $Stage -DestinationPath $Zip

# Installer
$Iscc = @(
  "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
  "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
  "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $Iscc) {
  choco install innosetup -y --no-progress | Out-Host
  $Iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
}
$ArchAllowed = if ($Arch -eq "aarch64") { "arm64" } else { "x64compatible" }
$License = Join-Path $Stage "licences\LICENSE-MIT"
if (-not (Test-Path $License)) {
  $License = Join-Path $Work "LICENSE.txt"
  Set-Content $License "$Name is free and open source software, licensed $($P.PRODUCT_LICENSE).`r`nSource: $($P.PRODUCT_REPO)"
}
# A stable GUID from the frozen install id, so upgrades replace the old install.
$InstallId = if ($P.INSTALL_ID) { $P.INSTALL_ID } else { $P.APP_ID }
$md5 = [System.Security.Cryptography.MD5]::Create()
$hash = $md5.ComputeHash([System.Text.Encoding]::UTF8.GetBytes($InstallId))
$Guid = ([guid]::new($hash)).ToString().ToUpper()
$OutputName = "$FileName-$Version-windows-$Arch-setup"
& $Iscc /Qp `
  "/DAppName=$Name" "/DAppVersion=$Version" "/DAppPublisher=$($P.PRODUCT_VENDOR)" `
  "/DAppUrl=$($P.PRODUCT_HOMEPAGE)" "/DAppRepo=$($P.PRODUCT_REPO)" "/DAppGuid=$Guid" `
  "/DAppExe=$AppExe" "/DProgId=$InstallId.pdf" "/DArchAllowed=$ArchAllowed" `
  "/DSourceDir=$Stage" "/DOutputDir=$Out" "/DOutputName=$OutputName" `
  "/DIconFile=$(Join-Path $Root 'packaging\icons\app.ico')" "/DLicenseFile=$License" `
  (Join-Path $Root "packaging\windows\installer.iss")
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
Sign-File (Join-Path $Out "$OutputName.exe")

Remove-Item -Recurse -Force $Work
Get-ChildItem $Out
