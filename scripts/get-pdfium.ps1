# Download the Pdfium DLL (bblanchon/pdfium-binaries) into vendor/pdfium. Not committed to git.
$ErrorActionPreference = "Stop"
$dest = Join-Path $PSScriptRoot "..\vendor\pdfium"
New-Item -ItemType Directory -Force $dest | Out-Null
$zip = Join-Path $env:TEMP "pdfium-win-x64.tgz"
Invoke-WebRequest "https://github.com/bblanchon/pdfium-binaries/releases/latest/download/pdfium-win-x64.tgz" -OutFile $zip
tar -xzf $zip -C $dest
Write-Host "Pdfium unpacked to $dest (bin\pdfium.dll)"
