use super::*;
use crate::sql::{
    Type, Value,
    parser::{ExprKind, login::Step},
};

impl Session {
    pub(crate) async fn login(&mut self, skip: bool) -> Result<(), SqlError> {
        self.start_extended_command().await?;
        let Ownership::Implicit(tx) = &mut self.ownership else {
            unreachable!()
        };
        let flag = tx.working.login_flag();
        let steps = tx.working.login_actions(&self.user, skip)?;
        tx.dirty = flag != tx.working.login_flag();
        for step in steps {
            match step {
                Step::Notice(message) => {
                    if self.settings.allows_notice() {
                        self.notices
                            .push(crate::sql::SqlError::new("00000", message));
                    }
                }
                Step::Insert(name, columns, mut values) => {
                    for expr in &mut values {
                        if matches!(&expr.kind, ExprKind::Column(..)) {
                            expr.kind =
                                ExprKind::Literal(Value::Text(self.user.clone()), Type::Name);
                        }
                    }
                    let Ownership::Implicit(tx) = &self.ownership else {
                        unreachable!()
                    };
                    let plan = engine::prepare_insert_with_context(
                        name,
                        Some(columns.into_iter().map(Into::into).collect()),
                        vec![values],
                        &tx.working,
                        &[],
                        self.evaluation_context().into(),
                    )?;
                    self.execute_prepared_insert(plan, &[]).await?;
                }
            }
        }
        self.sync().await?;
        self.take_transaction_ended();
        Ok(())
    }
}
