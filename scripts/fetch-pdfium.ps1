# Downloads a prebuilt PDFium library (bblanchon/pdfium-binaries) into .\pdfium
# Usage: powershell -ExecutionPolicy Bypass -File scripts\fetch-pdfium.ps1 [-Version 8206]
param([string]$Version = "8206")
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$Dest = Join-Path $Root "pdfium"
$Pkg = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "pdfium-win-arm64" } else { "pdfium-win-x64" }
$Url = "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F$Version/$Pkg.tgz"
$Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("pdfium-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $Tmp | Out-Null
try {
    Write-Host "Downloading $Url"
    Invoke-WebRequest -Uri $Url -OutFile (Join-Path $Tmp "pdfium.tgz")
    if (Test-Path $Dest) { Remove-Item -Recurse -Force $Dest }
    New-Item -ItemType Directory -Path $Dest | Out-Null
    # tar.exe ships with Windows 10 1803 and later
    tar -xzf (Join-Path $Tmp "pdfium.tgz") -C $Dest
    Write-Host "PDFium installed in $Dest"
    Get-ChildItem (Join-Path $Dest "bin")
} finally {
    Remove-Item -Recurse -Force $Tmp
}
