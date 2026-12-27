# Squeal

Read README.md, .arf/SPEC.md and the active slice before implementation.

- This is an independent Rust relational database, not a PostgreSQL proxy.
- .arf is a normal tracked directory. Do not run arf init or arf sync here.
- Use the source pin in upstream.toml. No silent target upgrades.
- Do not modify upstream SQL or expected output to claim a compatibility pass.
- Reference PostgreSQL runs are harness evidence, never Squeal passes.
- Keep compatibility, durability, isolation and operational readiness separate.
- Test real behavior. Never dispatch canned results based on fixture text.
- Unsupported SQL must fail explicitly. Do not accept commands as no-ops unless
  their supported semantics actually allow it.
- Start with explicit modules. Avoid premature crate splits and optimization.
- One feature branch per slice; merge with --no-ff. Never skip hooks.
- Before marking complete, record evidence, remaining gaps, and the exact command.
- Source downloaded to .cache and raw runs in evidence/runs are not committed.
- Public releases use YYYYMMDD. See docs/VERSIONING.md for source packaging and publication.
