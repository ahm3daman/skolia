# CI-style local check: fmt, clippy (no warnings), all tests. Run before committing.
$ErrorActionPreference = "Stop"
$root = Join-Path $PSScriptRoot ".."

$dll = Join-Path $root "vendor\pdfium\bin\pdfium.dll"
if (-not (Test-Path $dll)) {
    Write-Error "vendor\pdfium\bin\pdfium.dll is missing. Run scripts\get-pdfium.ps1 first."
    exit 1
}

Push-Location $root
try {
    # PowerShell does not stop when a program fails, so each step checks its own exit code.
    cargo fmt --all -- --check
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    cargo clippy --workspace --all-targets -- -D warnings
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    # The DLL is present (checked above), so the Pdfium tests run too.
    cargo test --workspace -- --include-ignored
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
finally {
    Pop-Location
}
