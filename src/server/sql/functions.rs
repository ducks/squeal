#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Function {
    BoolEq = 60,
    BoolNe = 84,
    InputIsValid = 6210,
    InputErrorInfo = 6211,
}

// Only executable functions belong here. PostgreSQL's pg_proc.dat supplies
// stable identities, not permission to advertise unimplemented functions.
const FUNCTIONS: &[(&str, Function)] = &[
    ("booleq", Function::BoolEq),
    ("boolne", Function::BoolNe),
    ("pg_input_is_valid", Function::InputIsValid),
    ("pg_input_error_info", Function::InputErrorInfo),
];

pub fn named(name: &str) -> Option<Function> {
    FUNCTIONS
        .iter()
        .find_map(|(candidate, function)| (*candidate == name).then_some(*function))
}

pub fn name_for_oid(oid: u32) -> Option<&'static str> {
    FUNCTIONS
        .iter()
        .find_map(|(name, function)| (*function as u32 == oid).then_some(*name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, Value, run};

    #[test]
    fn inventory_functions_execute_and_keep_distinct_identities() {
        let mut catalog = Catalog::default();
        for (index, (name, function)) in FUNCTIONS.iter().enumerate() {
            assert!(FUNCTIONS[..index].iter().all(|(prior_name, prior)| {
                name != prior_name && *function as u32 != *prior as u32
            }));
            let sql = match function {
                Function::BoolEq | Function::BoolNe => format!("SELECT {name}(true, false)"),
                Function::InputIsValid => format!("SELECT {name}('true', 'bool')"),
                Function::InputErrorInfo => format!("SELECT * FROM {name}('true', 'bool')"),
            };
            let expected = match function {
                Function::BoolEq => vec![Value::Bool(false)],
                Function::BoolNe | Function::InputIsValid => vec![Value::Bool(true)],
                Function::InputErrorInfo => vec![Value::Null; 4],
            };
            assert_eq!(run(&sql, &mut catalog).unwrap().rows, vec![expected]);
        }
    }

    #[test]
    fn unsupported_functions_and_wrong_call_contexts_fail() {
        let mut catalog = Catalog::default();
        for sql in [
            "SELECT version()",
            "SELECT boolin('true')",
            "SELECT booleq(true)",
            "SELECT pg_input_error_info('true', 'bool')",
            "SELECT * FROM booleq(true, false)",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42883", "{sql}");
        }
    }
}
