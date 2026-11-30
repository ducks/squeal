mod bind;
mod case;
mod engine;
#[cfg(test)]
mod extended_transaction_tests;
mod inference;
#[cfg(test)]
mod inference_tests;
mod minmax;
mod nullif;
mod order;
#[cfg(test)]
mod parameter_tests;
mod parameters;
mod parser;
#[cfg(test)]
mod prepare_tests;
#[cfg(test)]
mod tests;
mod transaction;
mod types;
#[cfg(test)]
mod write_prepare_tests;

pub use engine::{Catalog, Output};
pub use transaction::{Database, Session};
pub use types::SqlError;

#[cfg(test)]
pub fn run(query: &str, catalog: &mut Catalog) -> Result<Output, SqlError> {
    let statement = parser::parse(query)?;
    engine::execute(statement, catalog)
}
