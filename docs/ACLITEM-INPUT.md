# ACL input and role identity

USER, CURRENT_USER and CURRENT_ROLE read the active role on execution.
ACL text with an explicit grantor resolves ordinary role names, supports
the empty public grantee, and merges duplicate privileges and grant
options in PostgreSQL output order. CTAS retains the canonical text.

Ran `cargo fmt && cargo build --bin squeal && python3 tests/aclitem_input.py && make lint`.
All 14 observations matched PostgreSQL 18.7, including SET ROLE, bad
privileges, missing roles and CTAS. Quoted role names and implicit grantors
remain unsupported. Stored ACL text does not track future role renames.
