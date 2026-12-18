# Re-vet third-party Claude Code tools before installing or upgrading.
# Needs: git, Python 3.10+. Usage: powershell -File scripts/vet-tools.ps1 <git-url> [subpath]
param([Parameter(Mandatory=$true)][string]$Url, [string]$Sub = ".")
$ErrorActionPreference = "Stop"
$tmp = Join-Path $env:TEMP ("vet-" + [guid]::NewGuid().ToString("N"))
git clone --depth 1 $Url $tmp
python -m pip install --user skillspector
python -m skillspector scan (Join-Path $tmp $Sub) --no-llm --format json --output "$tmp\report.json"
Write-Host "Report: $tmp\report.json"
Write-Host "Read every flagged line yourself. Test files and other agents' adapters are usually noise."
