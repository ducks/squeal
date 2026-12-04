use super::*;

#[test]
fn left_join_null_rows_obey_row_and_payload_budgets() {
    let too_many = vec![vec![Value::Integer(1)]; MAX_ROWS + 1];
    assert_eq!(
        join_rows(
            too_many,
            &[],
            None,
            &[],
            Some(1),
            EvaluationContext::default()
        )
        .unwrap_err()
        .code,
        "54000"
    );
    let full_row = vec![Value::Text("x".repeat(MAX_BYTES - 24))];
    assert_eq!(
        join_rows(
            vec![full_row],
            &[],
            None,
            &[],
            Some(1),
            EvaluationContext::default()
        )
        .unwrap_err()
        .code,
        "54000"
    );
    let rows = vec![vec![Value::Integer(1)], vec![Value::Null]];
    assert_eq!(
        join_rows(rows, &[], None, &[], Some(2), EvaluationContext::default()).unwrap(),
        vec![
            vec![Value::Integer(1), Value::Null, Value::Null],
            vec![Value::Null, Value::Null, Value::Null],
        ]
    );
}
