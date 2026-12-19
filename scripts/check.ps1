# CI-style local check: fmt, clippy (no warnings), tests. Run before committing.
$ErrorActionPreference = "Stop"
$root = Join-Path $PSScriptRoot ".."

$dll = Join-Path $root "vendor\pdfium\bin\pdfium.dll"
if (-not (Test-Path $dll)) {
    Write-Error "vendor\pdfium\bin\pdfium.dll is missing. Run scripts\get-pdfium.ps1 first."
    exit 1
}

Push-Location $root
try {
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
}
finally {
    Pop-Location
}
