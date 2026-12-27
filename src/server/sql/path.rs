use super::{discovery::Kind::Path, functions::Function, types::*};

pub(super) fn evaluate(function: Function, input: Value) -> Result<Value> {
    let mut path = match input {
        Value::Null => return Ok(Value::Null),
        Value::Scalar(Path, path) => path,
        _ => return Err(SqlError::new("XX000", "invalid path operand")),
    };
    // Canonical paths store closure in the outer delimiters. Coincident
    // endpoints do not change this flag and closing adds no extra point.
    let open = path.starts_with('[');
    let target_open = match function {
        Function::IsOpen => return Ok(Value::Bool(open)),
        Function::IsClosed => return Ok(Value::Bool(!open)),
        Function::POpen => true,
        Function::PClose => false,
        _ => return Err(SqlError::new("XX000", "invalid path function")),
    };
    if open != target_open {
        let (left, right) = if target_open { ("[", "]") } else { ("(", ")") };
        path.replace_range(..1, left);
        path.replace_range(path.len() - 1.., right);
    }
    Ok(Value::Scalar(Path, path))
}
