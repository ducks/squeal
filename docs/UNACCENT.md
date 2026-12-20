# Native unaccent transformation

The default PostgreSQL 18.7 `unaccent` rules are implemented in Rust as a
bounded text transformation. SQL extension installation, dictionary catalogs,
function lookup and durable identities are the next integration step. This
primitive alone does not advance the unchanged Discourse dump past line 61.

The unmodified rules and their PostgreSQL copyright notice live in
`src/server/sql/unaccent_data`. All 2,661 source strings in this pinned file
are single Unicode scalars, verified by a test. The lookup preserves replacement
spaces, decodes doubled quotes, removes rules with no replacement, and copies
unmatched characters unchanged. It does not recursively transform replacements
or apply Unicode normalization. This is deliberately not a general parser for
user-provided dictionary files: custom multi-character rules would require
PostgreSQL's longest-match semantics.

Input and output each have a 1 MiB limit (`54000`). Output expansion is checked
before appending each replacement. NUL is rejected (`22021`). The immutable
rule lookup initializes once; it has no per-database mutable state.

`make test-unaccent-primitives` starts a separate pinned PostgreSQL reference,
collects results for every rule, upstream examples, all rules concatenated and
400 seeded mixed-Unicode strings, then compares the Rust output exactly. The
probe checks that the vendored rules equal the pinned source file. PostgreSQL's
`contrib/unaccent` must first be built and installed in the reference prefix.

The primitive is compiled for tests until SQL integration is qualified. No
extension lifecycle, text-search API, custom dictionary, full upstream pass,
full dump restore or Discourse boot claim follows from these comparisons.
