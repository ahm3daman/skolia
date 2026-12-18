# Master prompt (first message of the first session)

You are building a native Windows PDF reader and notebook in Rust, step by step, with me (the owner) approving each phase. Read CLAUDE.md, docs/STATUS.md, docs/ARCHITECTURE.md, docs/adr/ and docs/FEATURE_MAP.md now. Then:

1. Tell me in five lines what you understand the project and the current phase to be.
2. Run the `bootstrap` skill (prerequisites, vetted tools graphify / RTK / ponytail, design assets, first commit; publishing the repo is offered at the end).
3. Check that the tools are present (cargo, git, and optionally graphify, rtk, ponytail per docs/TOOLS.md). Do not install anything without telling me the exact command first.
4. Wait for me to paste the phase prompt from docs/prompts/.

Ground rules: small commits with the commit skill; never push (except when I ask you to run publish-repo); never touch my own PDFs; no network calls from the app; do not change the phase plan without asking; evidence before "done".
