# Type and sequence lookup context

User type parsing now follows the supplied lookup context. An internal Empty
context hides unqualified public enum and halfvec names in casts, typed literals
and column declarations. Explicit public names still resolve; builtin types stay
available through the implicit pg_catalog namespace. Dynamic type names passed to
pg_input_is_valid and pg_input_error_info follow the same rule.

Enum parameters already identified by OID remain usable when their type name is
hidden. Invalid labels report a qualified type name under Empty, including proper
identifier quoting. A PostgreSQL 18.7 probe confirms the missing-type and qualified
enum diagnostics; those observations are reference evidence, not Squeal SQL passes.

Sequence calls and defaults resolve names using the binding context. Hidden
unqualified names fail before changing the catalog or sequence. Explicit public
names and existing numeric identities remain valid. Bound calls retain their
resolved identity. Tests compare the complete serialized catalog before and after
rejected CREATE/ALTER defaults and sequence preparation.

Five new engine and codec tests cover these boundaries with real catalogs and
plans. Standard SQL, protocol and ActiveRecord regressions qualify the existing
public-path behavior separately.

SQL empty search_path remains rejected until prepared statement source retention
and reanalysis at Describe/Bind are implemented and qualified. Already-bound
portals must retain their targets through that change. The unchanged Discourse
dump therefore still stops at line 16; full restore and application boot remain
open gates.
