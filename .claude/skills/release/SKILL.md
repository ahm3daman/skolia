---
name: release
description: Prepare a release (version bump, changelog, tag instructions). Use when a phase gate is passed and the user wants a downloadable build.
disable-model-invocation: true
---
1. Confirm `phase-review` passed for the phase being released.
2. Bump the workspace version in `Cargo.toml`; update `CHANGELOG.md` (Keep a Changelog format) from `git log` since the last tag.
3. Commit as `chore(release): vX.Y.Z`.
4. Tell the user to run `git tag -a vX.Y.Z -m "..."` and `git push --follow-tags`; the `release.yml` workflow then builds the Windows zip and attaches it to a GitHub release. Do not tag or push yourself.
