mod bind;
mod engine;
mod parser;
#[cfg(test)]
mod tests;
mod types;

pub use engine::{Catalog, Output};
pub use types::SqlError;

pub fn run(query: &str, catalog: &mut Catalog) -> Result<Output, SqlError> {
    let statement = parser::parse(query)?;
    engine::execute(statement, catalog)
}
