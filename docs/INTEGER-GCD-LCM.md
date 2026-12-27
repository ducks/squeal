# Integer gcd and lcm

Squeal resolves integer and bigint overloads for gcd and lcm. An explicit
bigint input selects bigint. An integer paired with smallint or unknown
selects integer. Two smallint or unknown inputs have no unique overload.
Numeric overloads remain unsupported.

Unsigned magnitudes allow the signed minimum to participate in a GCD.
LCM returns zero for a zero operand and divides before multiplying to
avoid unnecessary overflow. The result must fit the selected signed
width. Unrepresentable results raise 22003 with the integer or bigint
error message. Both functions propagate NULL.

Run the validation commands in spec 090. The differential test reads all
twelve gcd and lcm statements directly from the pinned int4.sql and
int8.sql files. It also checks argument resolution, partial results,
prepared statement metadata, nulls and regproc identities. It compares
fields for successful results and rows, SQLSTATE and primary messages for
failures. PostgreSQL can fold constant overflow before RowDescription.
Squeal evaluates it during execution. This comparison covers the selected
statements only.
