# Run once, from this folder:  powershell -ExecutionPolicy Bypass -File install-dotfiles.ps1
# Moves the Claude Code configuration into its real hidden locations (they could not be copied there directly).
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
if (Test-Path .claude) { throw ".claude already exists; nothing done." }
Move-Item _install\dot-claude .claude
Move-Item _install\dot-github .github
Move-Item _install\dot-mcp.json .mcp.json
Remove-Item _install
Write-Host "Done. Now restart claude and paste docs/prompts/00-master.md"
