# Function and trigger implementation contract

At the reference audit, the unchanged Discourse dump stopped at its first CREATE
FUNCTION, reported by psql at line 118. It contains eight PL/pgSQL trigger functions and
five CREATE TRIGGER declarations. Seven functions raise a literal exception;
one checks a NEW field and returns NULL or NEW. Three declared functions have no
trigger attachment in this dump. Function definitions must remain independent
of their eventual trigger attachments.

The reference probe uses PostgreSQL 18.7. It verifies the pinned source archive,
the inspected source files and the installed postgres/initdb binary hashes. It
also creates every original function declaration unchanged. Generic functions
and tables exercise behavior separately from the application's names and text.
These are reference observations, not Squeal compatibility passes.

## Observed semantics

- Function creation and replacement roll back. Replacement retains its OID;
  rollback followed by recreation gets a different identity. The trigger return
  pseudo-type is OID 2279. Direct SQL calls to trigger functions fail with 0A000.
- The default function attributes are volatile, non-strict, security invoker,
  parallel unsafe and ordinary function kind. Duplicate definitions fail with
  42723. A missing target schema fails with 3F000.
- With check_function_bodies on, malformed PL/pgSQL fails during creation.
  With it off, the same text can be stored and attached to a trigger; invocation
  then fails. A NEW field referenced inside a body is resolved at execution,
  while an invalid NEW field in a trigger WHEN expression fails at attachment.
- BEFORE INSERT row triggers run after defaults but before NOT NULL checks.
  RETURN NULL skips the row, excludes it from the command count, and prevents
  later row triggers and constraints from running. A NULL IF condition does not
  enter its branch. RETURN NEW allows the row to continue.
- Matching triggers run by trigger name rather than creation order. WHEN false
  or NULL skips that trigger. UPDATE OF applies to the columns named by the
  UPDATE statement. INSERT also fires a combined INSERT OR UPDATE OF trigger.
- RAISE EXCEPTION defaults to SQLSTATE P0001. One failing row discards all rows
  staged by that INSERT or COPY; a transaction then remains failed until rollback.
  COPY invokes the same triggers and reports only retained rows in its command tag.
- Sequence defaults are evaluated before a skipped row. Their values remain
  consumed even when rows are skipped or a later row fails. An error stops
  evaluation of subsequent rows, so their defaults must not consume sequences.
- Triggers depend on their function identity. DROP FUNCTION without CASCADE
  fails with 2BP01 when attached triggers exist. CASCADE removes those triggers
  while retaining the table. Function replacement changes behavior without
  changing the attached trigger's identity reference.

## Native implementation sequence

1. Add bounded dollar-quoted string tokens and function declaration parsing.
   Preserve body text, quoted identifiers, character positions and statement
   boundaries. Dollar-quoted content is not outer SQL, and cannot be split at
   embedded semicolons or interpreted as parameters.
2. Add durable routine definitions with schema/function identities, declared
   language/return type, body text and versioned native representation. Honor
   check_function_bodies validation timing. Unsupported languages or body
   operations must fail explicitly; storing a declaration cannot silently turn
   its body into a no-op. Existing catalogs recover without invented routines.
3. Compile and execute a bounded PL/pgSQL subset through general syntax nodes:
   blocks, RAISE EXCEPTION, RETURN NEW/NULL and IF over typed NEW fields. Keep
   NULL semantics, evaluation order, diagnostic codes and resource bounds
   explicit. Do not dispatch by function name or application message text.
4. Store real trigger definitions and dependencies. Support schema-qualified
   function lookup, row timing/events, UPDATE OF column lists and typed WHEN
   predicates. The captured ANY(ARRAY[...]) predicate needs general array/ANY
   expression support, not a special case for the pageview table.
5. Integrate BEFORE-row execution between default evaluation and constraints in
   the common INSERT/COPY path. Keep rows staged until statement success, release
   skipped-row budget, count only retained rows, and preserve nontransactional
   sequence effects. Prepared writes must observe current triggers and function
   replacement rather than bypassing them through cached plans.
6. Qualify declaration/body/attachment errors, stale references, rollback,
   catalog corruption and both storage layouts. Replay the unchanged dump and
   continue at its actual next blocker. Full PL/pgSQL, arbitrary SQL in bodies,
   additional trigger kinds, UPDATE execution and administrative lifecycle forms
   require their own explicit coverage before being claimed.

The current writer already evaluates defaults row by row and publishes staged
rows only after all rows succeed. Trigger execution belongs inside that loop,
before NOT NULL and CHECK enforcement. Its early capacity and memory checks
also need review for skipped rows. Persistent function/trigger state and name
resolution must include the existing custom schema registry.

## Reproduce

```sh
nix-shell --run 'make test-function-trigger-reference'
```

The probe records 95 SQL/COPY observations with complete protocol events. The
[milestone evidence](../evidence/milestones/011b72-function-trigger-contract.json)
records source hashes and limitations. Subsequent
[durable function support](TRIGGER-FUNCTIONS.md) now passes those declarations;
trigger attachment and writer execution remain unfinished. The last measured
upstream whole-file score remains 2/235.
