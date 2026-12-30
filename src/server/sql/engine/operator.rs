use super::*;
use crate::sql::operator::{Action, Command, Operator, Options, planner};

fn changed(key: &str) -> SqlError {
    SqlError::new(
        "42P13",
        format!("operator attribute \"{key}\" cannot be changed if it has already been set"),
    )
}

impl Catalog {
    fn find_op(&self, name: &str, args: [Type; 2]) -> Option<u32> {
        self.routines
            .operators
            .iter()
            .find(|(_, o)| o.name == name && o.args == args)
            .map(|(&k, _)| k)
    }
    fn shell_operator(&mut self, name: String, args: [Type; 2]) -> Result<u32> {
        let base_comparison = matches!(name.as_str(), "=" | "<>")
            && matches!(args[0], Type::Base(_))
            && args[0] == args[1];
        if !base_comparison
            && matches!(
                name.as_str(),
                "=" | "<>"
                    | "!="
                    | "<"
                    | ">"
                    | "<="
                    | ">="
                    | "<<"
                    | ">>"
                    | "%"
                    | "^"
                    | "&"
                    | "|"
                    | "#"
                    | "||"
                    | "~~"
                    | "~"
                    | "!~"
            )
        {
            return Err(SqlError::new(
                "0A000",
                "overloading built-in operator names is unsupported",
            ));
        }
        let oid = self.reserve_relation_oid()?;
        self.routines.operators.insert(
            oid,
            Operator {
                name,
                owner: 10,
                args,
                code: 0,
                links: [0, 0],
                planner: [0, 0],
                merges: false,
                hashes: false,
            },
        );
        Ok(oid)
    }
    pub(super) fn operator(&mut self, command: Command, owner: u32) -> Result<&'static str> {
        let Command {
            name,
            args,
            action,
            schema,
            ..
        } = command;
        let existing = self.find_op(&name, args);
        let missing = || {
            let left = if args[0] == Type::Unknown {
                String::new()
            } else {
                format!("{} ", args[0].display_name())
            };
            let name = schema
                .as_ref()
                .map_or_else(|| name.clone(), |s| format!("{s}.{name}"));
            SqlError::new(
                "42883",
                format!(
                    "operator does not exist: {left}{name} {}",
                    args[1].display_name()
                ),
            )
        };
        let (id, opts, tag) = match action {
            Action::Invalid => {
                return Err(SqlError::new(
                    "42P13",
                    "operator function must be specified",
                ));
            }
            Action::Comment => {
                existing.ok_or_else(missing)?;
                return Err(SqlError::new("0A000", "operator comments are unsupported"));
            }
            Action::Drop => {
                let id = existing.ok_or_else(missing)?;
                if self.hash_operator_dependency(id) {
                    return Err(SqlError::new(
                        "2BP01",
                        "cannot drop operator because a hash operator class depends on it",
                    ));
                }
                self.routines.operators.remove(&id);
                for op in self.routines.operators.values_mut() {
                    for link in &mut op.links {
                        if *link == id {
                            *link = 0
                        }
                    }
                }
                return Ok("DROP OPERATOR");
            }
            Action::Create(function, opts) => {
                let code = crate::sql::operator::resolve(&function, args)
                    .or_else(|| {
                        self.routines.resolve_signature(
                            "public",
                            &function,
                            crate::sql::operator::args(&args),
                        )
                    })
                    .ok_or_else(|| {
                        SqlError::new(
                            "42883",
                            format!(
                                "function {function}({}, {}) does not exist",
                                args[0].display_name(),
                                args[1].display_name()
                            ),
                        )
                    })?;
                let id = match existing {
                    Some(id) if self.routines.operators[&id].code == 0 => id,
                    Some(_) => {
                        return Err(SqlError::new(
                            "42723",
                            format!("operator {name} already exists"),
                        ));
                    }
                    None => self.shell_operator(name, args)?,
                };
                self.routines.operators.get_mut(&id).unwrap().owner = owner;
                self.routines.operators.get_mut(&id).unwrap().code = code;
                let op = &self.routines.operators[&id];
                if op.links[1] != 0 && op.result(&self.routines) != Some(Type::Bool) {
                    return Err(SqlError::new(
                        "42P13",
                        "only boolean operators can have negators",
                    ));
                }
                for (i, key) in ["commutator", "negator"].iter().enumerate() {
                    if let Some(peer) = self.routines.operators.get(&op.links[i]) {
                        if [opts.commutator.as_ref(), opts.negator.as_ref()][i]
                            .is_some_and(|target| *target != peer.name)
                        {
                            return Err(SqlError::new(
                                "42P13",
                                format!(
                                    "{key} operator {} is already the {key} of operator {}",
                                    peer.name, op.name
                                ),
                            ));
                        }
                        if peer.result(&self.routines) != op.result(&self.routines) {
                            return Err(SqlError::new(
                                "42P13",
                                format!(
                                    "{key} operator {} does not return the same data type as operator {}",
                                    peer.name, op.name
                                ),
                            ));
                        }
                    }
                }

                (id, opts, "CREATE OPERATOR")
            }
            Action::Alter(opts) => (existing.ok_or_else(missing)?, opts, "ALTER OPERATOR"),
        };
        self.update_operator(id, opts)?;
        Ok(tag)
    }
    fn update_operator(&mut self, id: u32, opts: Options) -> Result<()> {
        let op = self.routines.operators.get_mut(&id).unwrap();
        if op.code == 0 {
            return Err(SqlError::new("42809", "cannot alter a shell operator"));
        }
        for (key, field, value) in [
            ("hashes", &mut op.hashes, opts.hashes),
            ("merges", &mut op.merges, opts.merges),
        ] {
            if let Some(v) = value {
                if *field && !v {
                    return Err(changed(key));
                }
                *field = v
            }
        }
        for (i, f) in [opts.restrict, opts.join].into_iter().enumerate() {
            if let Some(name) = f {
                let oid = planner(&self.routines, &name, i)?;
                self.routines.operators.get_mut(&id).unwrap().planner[i] = oid
            }
        }
        for (i, target) in [opts.commutator, opts.negator].into_iter().enumerate() {
            let Some(name) = target else { continue };
            let key = ["commutator", "negator"][i];
            let current = &self.routines.operators[&id];
            let args = current.peer_args(i);
            let peer = self.find_op(&name, args);
            if current.links[i] != 0 && Some(current.links[i]) != peer {
                return Err(changed(key));
            }
            if i == 1 && peer == Some(id) {
                return Err(SqlError::new("42P13", "operator cannot be its own negator"));
            }
            if args == [Type::Int4; 2] {
                if name == "<<" && current.result(&self.routines) != Some(Type::Int4) {
                    return Err(SqlError::new(
                        "42P13",
                        format!(
                            "{key} operator {name} does not return the same data type as operator {}",
                            current.name
                        ),
                    ));
                }
                if name == "=" || name == "<>" {
                    let target = if (i == 0) == (name == "=") { "=" } else { "<>" };
                    return Err(SqlError::new(
                        "42P13",
                        format!("{key} operator {name} is already the {key} of operator {target}"),
                    ));
                }
            }
            let other = match peer {
                Some(id) => id,
                None => {
                    let owner = current.owner;
                    let peer = self.shell_operator(name.clone(), args)?;
                    self.routines.operators.get_mut(&peer).unwrap().owner = owner;
                    peer
                }
            };
            let ops = &mut self.routines.operators;
            let previous = ops[&other].links[i];
            if previous != 0 && previous != id {
                return Err(SqlError::new(
                    "42P13",
                    format!(
                        "{key} operator {name} is already the {key} of operator {}",
                        ops[&previous].name
                    ),
                ));
            }
            if self.routines.operators[&other].code != 0
                && self.routines.operators[&other].result(&self.routines)
                    != self.routines.operators[&id].result(&self.routines)
            {
                return Err(SqlError::new(
                    "42P13",
                    format!(
                        "{key} operator {name} does not return the same data type as operator {}",
                        self.routines.operators[&id].name
                    ),
                ));
            }
            self.routines.operators.get_mut(&id).unwrap().links[i] = other;
            self.routines.operators.get_mut(&other).unwrap().links[i] = id;
        }
        Ok(())
    }
}
