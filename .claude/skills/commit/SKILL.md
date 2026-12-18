---
name: commit
description: Make a clean, well-described git commit. Use whenever a task is done and tests pass.
disable-model-invocation: true
---
This repo's history is public and is the project's record, so commits matter.

1. `git status` and `git diff --staged`; stage only files for one logical change (`git add <paths>`, never `git add -A` blindly).
2. Message format (Conventional Commits): `type(scope): summary` where type is feat, fix, perf, refactor, test, docs, build, ci, chore; scope is a crate or `phaseN`. Summary under 72 chars, imperative.
3. Body: why, not what; mention the feature id (e.g. `Refs F2.3`) and any new dependency with the reason.
4. Never amend or rewrite commits already pushed. Never force-push. Never commit secrets, PDFs from outside `tests/corpus/`, or the Pdfium DLL.
5. Do not push; tell the user it is ready.
