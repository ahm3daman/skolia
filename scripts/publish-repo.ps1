# One-time: create the GitHub repo so that only YOU can change it, but anyone can clone, build and download it.
# Needs: git, GitHub CLI (`winget install GitHub.cli`), and `gh auth login` done once.
# Usage: powershell -File scripts/publish-repo.ps1 -Name scholiast [-Private]
param([Parameter(Mandatory=$true)][string]$Name, [switch]$Private)
$ErrorActionPreference = "Stop"
$me = gh api user --jq .login
(Get-Content .github/CODEOWNERS) -replace "@OWNER", "@$me" | Set-Content .github/CODEOWNERS
if (-not (Test-Path .git)) { git init -b main }
git add -A
git commit -m "chore: initial project kit (docs, Claude Code setup, phase plan)"
$vis = if ($Private) { "--private" } else { "--public" }
gh repo create "$me/$Name" $vis --source . --remote origin --push --description "Native PDF reader and notebook in Rust"
# Nobody else gets write access: collaborators are none by default. Lock down the rest.
gh repo edit "$me/$Name" --enable-wiki=false --enable-projects=false --delete-branch-on-merge
@'
{
  "name": "protect main",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["~DEFAULT_BRANCH"], "exclude": [] } },
  "rules": [ { "type": "deletion" }, { "type": "non_fast_forward" } ],
  "bypass_actors": []
}
'@ | gh api -X POST "repos/$me/$Name/rulesets" --input - | Out-Null
@'
{ "name": "protect release tags", "target": "tag", "enforcement": "active",
  "conditions": { "ref_name": { "include": ["refs/tags/v*"], "exclude": [] } },
  "rules": [ { "type": "deletion" }, { "type": "non_fast_forward" } ], "bypass_actors": [] }
'@ | gh api -X POST "repos/$me/$Name/rulesets" --input - | Out-Null
# Workflows from forks need your approval; default token is read-only.
gh api -X PUT "repos/$me/$Name/actions/permissions/workflow" -f default_workflow_permissions=read | Out-Null
try { gh api -X PUT "repos/$me/$Name/actions/permissions/fork-pr-contributor-approval" -f approval_policy=all_external_contributors | Out-Null } catch { Write-Warning "Set 'Require approval for all outside collaborators' manually: Settings > Actions > General." }
Write-Host "Done: https://github.com/$me/$Name"
Write-Host "Check: Settings > Collaborators must list only you. Turn on 2FA for your account."
