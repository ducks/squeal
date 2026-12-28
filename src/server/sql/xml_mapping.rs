use super::{
    bind::{self, Bound, Kind},
    types::*,
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Operation {
    Table,
    Query,
    Schema,
    Cursor,
    CursorSchema,
    Forest,
}

pub(super) fn resolve(name: &str) -> Option<Operation> {
    match name {
        "table_to_xml" | "table_to_xmlschema" | "table_to_xml_and_xmlschema" => {
            Some(Operation::Table)
        }
        "query_to_xml" | "query_to_xmlschema" | "query_to_xml_and_xmlschema" => {
            Some(Operation::Query)
        }
        "schema_to_xml" | "schema_to_xmlschema" | "schema_to_xml_and_xmlschema" => {
            Some(Operation::Schema)
        }
        "cursor_to_xml" => Some(Operation::Cursor),
        "cursor_to_xmlschema" => Some(Operation::CursorSchema),
        "xmlforest" => Some(Operation::Forest),
        _ => None,
    }
}

pub(super) fn bind(name: &str, op: Operation, args: Vec<Bound>) -> Result<Bound> {
    use Type::*;
    let signature: &[Type] = match op {
        Operation::Table => &[Regclass, Bool, Bool, Text],
        Operation::Query => &[Text, Bool, Bool, Text],
        Operation::Schema => &[Name, Bool, Bool, Text],
        Operation::Cursor => &[RefCursor, Int4, Bool, Bool, Text],
        Operation::CursorSchema => &[RefCursor, Bool, Bool, Text],
        Operation::Forest => &[],
    };
    let args = if op == Operation::Forest {
        if args.is_empty() {
            return Err(SqlError::new("42601", "XMLFOREST requires a named column"));
        }
        args
    } else {
        if args.len() != signature.len() {
            return Err(SqlError::new(
                "42883",
                format!("invalid arguments to {name}"),
            ));
        }
        args.into_iter()
            .zip(signature)
            .map(|(a, &ty)| bind::coerce(a, ty))
            .collect::<Result<_>>()?
    };
    Ok(Bound {
        ty: Scalar(super::discovery::Kind::Xml),
        label: name.into(),
        kind: Kind::XmlMapping(op, args),
    })
}

// The pinned server and this build lack libxml. Resolve relations, input
// types and strict arguments before testing the optional mapping facility.
pub(super) fn execute(
    op: Operation,
    args: &[Bound],
    row: &[Value],
    params: &[Value],
    ctx: EvaluationContext,
) -> Result<Value> {
    let mut cursor = None;
    let mut count = 0;
    let mut null = false;
    for arg in args {
        match bind::evaluate(arg, row, params, ctx)? {
            Value::Null => null = true,
            Value::Text(name) if arg.ty == Type::RefCursor => cursor = Some(name),
            Value::Integer(n) => count = n,
            _ => {}
        }
    }
    if op != Operation::Forest && null {
        return Ok(Value::Null);
    }
    if matches!(op, Operation::Cursor | Operation::CursorSchema) {
        if let (Some(frame), Some(name)) = (ctx.portals, cursor) {
            frame.fetch_for_mapping(&name, count)?;
        }
    }
    Err(SqlError::new("0A000", "unsupported XML feature")
        .detail("This functionality requires the server to be built with libxml support."))
}
