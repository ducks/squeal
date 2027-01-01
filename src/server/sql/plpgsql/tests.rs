use super::*;

fn columns() -> Vec<Column> {
    vec![Column {
        qualifier: None,
        name: "source".into(),
        ty: Type::Int4,
    }]
}

fn invoke(body: &str, value: Value) -> Result<Action> {
    Program::compile(body)?.invoke(&columns(), &[value], EvaluationContext::default())
}

#[test]
fn ordered_branches_null_and_early_returns() {
    let body = "BEGIN IF NEW.source = 1 THEN RETURN NULL; ELSIF NEW.source = 2 THEN RETURN NEW; ELSE NULL; END IF; RAISE EXCEPTION 'later'; END";
    assert_eq!(invoke(body, Value::Integer(1)).unwrap(), Action::Skip);
    assert_eq!(invoke(body, Value::Integer(2)).unwrap(), Action::Keep);
    assert_eq!(invoke(body, Value::Null).unwrap_err().message, "later");
    assert_eq!(
        invoke(
            "BEGIN BEGIN RETURN NEW; END; RAISE 'unreachable'; END",
            Value::Null
        )
        .unwrap(),
        Action::Keep
    );
    assert_eq!(
        invoke(
            "BEGIN IF NULL THEN RETURN NULL; END IF; RETURN NEW; END",
            Value::Null
        )
        .unwrap(),
        Action::Keep
    );
}

#[test]
fn row_fields_are_bound_when_reached_and_rebound_per_invocation() {
    let body = "BEGIN IF NEW.source = 0 THEN RETURN NEW; END IF; IF NEW.absent = 1 THEN RETURN NULL; END IF; RETURN NEW; END";
    assert_eq!(invoke(body, Value::Integer(0)).unwrap(), Action::Keep);
    assert_eq!(invoke(body, Value::Integer(1)).unwrap_err().code, "42703");
    let program =
        Program::compile("BEGIN IF NEW.source = 1 THEN RETURN NULL; END IF; RETURN NEW; END")
            .unwrap();
    assert_eq!(
        program
            .invoke(
                &columns(),
                &[Value::Integer(1)],
                EvaluationContext::default()
            )
            .unwrap(),
        Action::Skip
    );
    let reordered = vec![
        Column {
            qualifier: None,
            name: "other".into(),
            ty: Type::Int4,
        },
        columns().remove(0),
    ];
    assert_eq!(
        program
            .invoke(
                &reordered,
                &[Value::Integer(1), Value::Integer(0)],
                EvaluationContext::default()
            )
            .unwrap(),
        Action::Keep
    );
}

#[test]
fn exception_text_and_missing_return_are_real_errors() {
    assert_eq!(
        invoke("BEGIN RAISE EXCEPTION '100%% done; $1'; END", Value::Null).unwrap_err(),
        SqlError::new("P0001", "100% done; $1")
    );
    assert_eq!(
        invoke("BEGIN NULL; END", Value::Null).unwrap_err().code,
        "2F005"
    );
    assert_eq!(
        Program::compile("BEGIN RAISE 'missing %'; END")
            .unwrap_err()
            .code,
        "42601"
    );
}

#[test]
fn before_insert_assignment_changes_the_returned_row() {
    let body = Program::compile("BEGIN NEW.source := 1; RETURN NEW; END").unwrap();
    let mut row = [Value::Null];
    let context = EvaluationContext::default();
    assert_eq!(
        body.invoke_event(&columns(), &mut row, context, "INSERT", false)
            .unwrap(),
        Action::Keep
    );
    assert_eq!(row, [Value::Integer(1)]);
    assert_eq!(
        body.invoke_event(&columns(), &mut row, context, "UPDATE", false)
            .unwrap_err()
            .code,
        "0A000"
    );
}

#[test]
fn unsupported_operations_are_never_silently_ignored() {
    for body in [
        "BEGIN PERFORM 1; RETURN NEW; END",
        "BEGIN NEW.source := now(); RETURN NEW; END",
        "BEGIN LOOP RETURN NEW; END LOOP; END",
        "BEGIN RAISE WARNING 'warning'; RETURN NEW; END",
        "BEGIN RAISE EXCEPTION '%', NEW.source; END",
        "BEGIN RAISE EXCEPTION 'custom' USING ERRCODE='22000'; END",
        "BEGIN RETURN OLD.source; END",
        "BEGIN IF now() IS NULL THEN RETURN NULL; END IF; RETURN NEW; END",
        "BEGIN IF $1 THEN RETURN NULL; END IF; RETURN NEW; END",
        "DECLARE value int; BEGIN RETURN NEW; END",
    ] {
        assert_eq!(Program::compile(body).unwrap_err().code, "0A000", "{body}");
    }
    assert_eq!(
        invoke(
            "BEGIN IF 1 THEN RETURN NEW; END IF; RETURN NULL; END",
            Value::Null
        )
        .unwrap_err()
        .code,
        "0A000"
    );
}

#[test]
fn syntax_and_resource_limits_are_enforced() {
    for body in [
        "BEGIN RETURN NEW END",
        "BEGIN IF true RETURN NEW; END IF; END",
        "BEGIN RETURN NEW;",
        "BEGIN RETURN NEW; END;;",
        "BEGIN\0END",
    ] {
        assert_eq!(Program::compile(body).unwrap_err().code, "42601", "{body}");
    }
    assert_eq!(
        Program::compile(&" ".repeat(MAX_BODY_BYTES + 1))
            .unwrap_err()
            .code,
        "54000"
    );
    let body = format!("BEGIN {} RETURN NEW; END", "NULL;".repeat(MAX_STATEMENTS));
    assert_eq!(Program::compile(&body).unwrap_err().code, "54000");
    let body = format!(
        "{} RETURN NEW; {}",
        "BEGIN ".repeat(MAX_DEPTH + 2),
        "END;".repeat(MAX_DEPTH + 2)
    );
    assert_eq!(Program::compile(&body).unwrap_err().code, "54000");
    let program = Program::compile("BEGIN RETURN NEW; END").unwrap();
    assert_eq!(
        program
            .invoke(&columns(), &[], EvaluationContext::default())
            .unwrap_err()
            .code,
        "XX000"
    );
}

#[test]
#[ignore = "requires live PostgreSQL observations from tests/trigger_body.py"]
fn postgres_reference_cases() {
    #[derive(serde::Deserialize)]
    struct Outcome {
        action: Option<String>,
        code: Option<String>,
        message: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Case {
        name: String,
        body: String,
        columns: Vec<(String, String)>,
        rows: Vec<Vec<serde_json::Value>>,
        compile_code: Option<String>,
        outcomes: Vec<Outcome>,
    }
    let path = std::env::var("SQUEAL_TRIGGER_BODY_REFERENCE").expect("reference path required");
    let cases: Vec<Case> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let program = Program::compile(&case.body);
        assert_eq!(
            program.as_ref().err().map(|e| e.code),
            case.compile_code.as_deref(),
            "{}: {program:?}",
            case.name
        );
        let Ok(program) = program else {
            continue;
        };
        let columns: Vec<_> = case
            .columns
            .iter()
            .map(|(name, ty)| Column {
                name: name.clone(),
                qualifier: None,
                ty: Type::named(ty).unwrap(),
            })
            .collect();
        assert_eq!(case.rows.len(), case.outcomes.len());
        for (row, expected) in case.rows.into_iter().zip(case.outcomes) {
            let row: Vec<_> = row
                .into_iter()
                .zip(&columns)
                .map(|(value, column)| match value {
                    serde_json::Value::Null => Value::Null,
                    value => {
                        let text = value
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| value.to_string());
                        cast(Value::Text(text), Type::Unknown, column.ty).unwrap()
                    }
                })
                .collect();
            let actual = program.invoke(&columns, &row, EvaluationContext::default());
            assert_eq!(
                actual.as_ref().err().map(|e| e.code),
                expected.code.as_deref(),
                "{}: {actual:?}",
                case.name
            );
            match actual {
                Ok(action) => assert_eq!(
                    Some(match action {
                        Action::Keep => "keep",
                        Action::Skip => "skip",
                        Action::Old => "old",
                    }),
                    expected.action.as_deref(),
                    "{}",
                    case.name
                ),
                Err(error) => {
                    if let Some(message) = expected.message {
                        assert_eq!(error.message, message, "{}", case.name);
                    }
                }
            }
        }
    }
}

#[test]
fn statement_record_info() {
    let program = Program::compile(
        r#"
        DECLARE payload record;
        BEGIN
          WITH source AS (SELECT 4 AS n, true AS flag, 'x'::text AS label)
          SELECT INTO payload (to_jsonb(t)) AS item FROM source t;
          RAISE INFO 'row %% %', payload.item::text;
          SELECT INTO payload 9 AS amount;
          RAISE INFO 'amount %', payload.amount;
          SELECT INTO payload 3 AS n WHERE false;
          RAISE INFO 'missing %', payload.n;
          RETURN NEW;
        END;
    "#,
    )
    .unwrap();
    let tx = crate::sql::txid::Transaction::default();
    let context = EvaluationContext {
        txid: Some(&tx),
        ..Default::default()
    };
    let mut catalog = Catalog::default();
    program
        .invoke_statement(context, |query| {
            engine::execute_with_context(parser::Statement::Select(query), &mut catalog, context)
        })
        .unwrap();
    let notices = tx.take_notices();
    assert_eq!(notices.len(), 3);
    assert!(notices.iter().all(|n| n.info && n.code == "00000"));
    assert_eq!(
        notices[0].message,
        r#"row % {"n": 4, "flag": true, "label": "x"}"#
    );
    assert_eq!(notices[1].message, "amount 9");
    assert_eq!(notices[2].message, "missing <NULL>");
    for body in [
        "BEGIN SELECT INTO r 3 AS n; RETURN NEW; END",
        "DECLARE r record; BEGIN WITH s AS (SELECT 1 AS x) SELECT INTO r to_jsonb(f) FROM s g; RETURN NEW; END",
        "DECLARE r record; BEGIN WITH s AS (SELECT 1 AS x) SELECT INTO r to_jsonb(f) FROM s f WHERE false; RETURN NEW; END",
    ] {
        assert!(Program::compile(body).is_err(), "{body}");
    }
}
