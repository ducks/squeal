# Typed arrays

Slice 011b14 implements int4[], int8[], text[], varchar[] and inet[], the five
array element types present in the retained Discourse schema's 40 array columns.
This is engine support for those types, not a completed snapshot import.

Arrays retain their element type, dimensions, signed lower bounds and row-major
elements. Empty arrays have zero dimensions. SQL NULL, an empty array, a NULL
element, the string `NULL` and an empty string remain distinct. Multidimensional
input must be rectangular. Escaping and output quoting preserve punctuation,
whitespace, Unicode and backslashes. The scalar element codecs remain responsible
for actual integer, string and address semantics.

SQL accepts array type suffixes and their catalog names. Casts and assignments
apply element typmods: explicit varchar(2)[] casts truncate each element, whereas
assignment rejects non-space excess. Array-to-array casts reuse scalar casts;
same-element comparisons, sorting, DISTINCT, conditional expressions and IN
operate on typed values. NULL elements sort after non-NULL elements and compare
equal to each other. Equal contents with different dimensions or lower bounds
remain distinct. Numeric array COALESCE can choose int8[] from int4[] and int8[].
Cross-element array equality is rejected rather than using enum ordering.

Text and binary protocol paths preserve shape, bounds and values. Binary arrays
use PostgreSQL's dimension/flag/element-OID header and length-delimited scalar
values. COPY applies the normal outer text decoding before array input. Both WAL
and checkpoint recovery preserve the same typed representation; recovery rejects
invalid shapes, bounds, element identities and values even with a valid checksum.

## Catalogs and clients

The five catalog entries share the real array_in routine (OID 750), with their
own typelem identities. The callable routine accepts cstring, element OID and
typmod, and returns PostgreSQL's anyarray pseudotype (OID 2277), not a guessed
concrete result type. Its output is usable as text/binary data; a cast from
anyarray to a concrete array type is rejected as PostgreSQL does. The separate
anyarray_in routine preserves PostgreSQL's rejection of non-NULL direct input.
Pseudotypes cannot be stored as table columns.

Actual ActiveRecord discovers and decodes integer, varchar and inet arrays,
including empty and NULL values, and executes prepared integer-array binds.
Cast result labels distinguish int[] (`int4`) from its catalog spelling `_int4`;
varchar-array result metadata retains the element typmod.

## Bounds and remaining gaps

Input is limited to 1 MiB, six dimensions, 10,000 elements and a conservative
32 MiB value budget. Counts, products and bounds are checked before allocation.
Squeal-specific capacity limits return 0A000, including through pg_input_*;
they must not classify otherwise valid PostgreSQL syntax as invalid. Genuine
PostgreSQL dimension and bound errors retain their own error codes.

Array values are boxed so they do not enlarge every scalar Value. Parameter
budgets charge arrays, and portal snapshots include retained vectors, strings
and the boxed structure. Regression tests exercise those accounting boundaries.

Scalar [ANY/SOME/ALL comparisons](SCALAR-ARRAY-COMPARISONS.md) now execute over
concrete array values, columns and parameters.

Native [ARRAY constructors](ARRAY-CONSTRUCTORS.md) infer or explicitly cast
supported element types and build bounded multidimensional values.

Only the five listed element types are implemented. Subscripting/slicing,
containment, manipulation functions, alternate
array_nulls behavior and explicit numeric dimension declarations remain outside
this slice. General mixed-element common-type selection is incomplete. Operators
on polymorphic anyarray results explicitly reject with 0A000; ordinary concrete
array columns and expressions use their implemented element operators. Invalid
input tests compare SQLSTATE separately and do not claim full diagnostic parity.

## Validation

```sh
nix-shell --run 'make test lint test-sql'
nix-shell --run 'make test-storage test-wire test-extended-wire test-named-wire test-settings-wire test-transactions'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

The focused suite contains 33 exact SQL comparisons, 58 exact wire conversations,
18 invalid-input/type SQLSTATE checks, atomic typmod-assignment checks, COPY and
result-label scripts. A deterministic seed generates 300 arrays across the five
types and compares 900 exact text/binary conversations with PostgreSQL. Full
regression counts and hashes belong to the [qualification report](../evidence/milestones/011b14-arrays.json).
The unchanged upstream score remains 2/235; the whole schedule is not rerun here.
