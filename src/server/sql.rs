mod acl_functions;
mod address_money;
mod aggregate_catalog;
pub(crate) mod array;
mod array_cast;
mod array_constructor;
mod array_position;
mod attribute_args;
mod base;
mod binary_string;
mod bind;
pub(crate) mod bits;
mod bytea;
mod case;
mod case_data;
mod catalog_fk_data;
mod char_type;
pub(crate) mod clock;
mod clock_types;
mod collation;
mod column_functions;
mod conversion_catalog;
pub(crate) mod copy_input;
mod cstring;
pub(crate) mod date;
mod dbsize;
mod decimal;
pub(crate) mod discovery;
pub(crate) mod domains;
pub(crate) mod encoding;
mod engine;
mod enum_functions;
pub(crate) mod enums;
#[cfg(test)]
mod extended_transaction_tests;
pub(crate) mod extensions;
pub(crate) mod float4;
pub(crate) mod float8;
mod float_math;
mod functions;
mod geometry;
pub(crate) mod halfvec;
mod halfvec_cast;
pub(crate) mod halfvec_type;
mod hash_functions;
pub(crate) mod hstore;
mod hstore_cast;
mod hstore_functions;
mod identifiers;
mod in_list;
mod index_properties;
pub(crate) mod inet;
mod inference;
#[cfg(test)]
mod inference_tests;
pub(crate) mod int4range;
mod integer;
pub(crate) mod json;
pub(crate) mod jsonb;
mod jsonb_cast;
pub(crate) mod jsonpath;
mod keywords;
mod large_object;
mod lsn;
mod mac;
mod minmax;
mod money;
mod network;
mod notify;
mod nullif;
mod number_format;
pub(crate) mod numeric;
mod oid;
mod operator;
mod order;
#[cfg(test)]
mod parameter_tests;
mod parameters;
mod parser;
mod password;
mod path;
mod pglz;
mod plpgsql;
#[cfg(test)]
mod prepare_tests;
mod prepared;
#[cfg(test)]
mod prepared_statement_tests;
mod product;
mod random_call;
mod random_stream;
pub(crate) mod ranges;
mod raw_text;
pub(crate) mod record;
pub(crate) mod reg_alias;
pub mod regclass;
mod regproc;
pub(crate) mod regress_module;
pub(crate) mod regtype;
mod relation;
mod restore_args;
pub(crate) mod routines;
mod scalar_array;
mod scalar_gin;
mod sequence;
mod session_call;
mod settings;
mod settings_state;
mod similar;
#[cfg(test)]
mod tests;
mod text_like;
mod text_search_fields;
pub(crate) mod tid;
pub(crate) mod timestamp;
mod timestamp_fields;
pub(crate) mod timestamptz;
pub(crate) mod timetz;
pub(crate) mod timezone;
mod transaction;
mod trigram;
mod trigram_functions;
pub(crate) mod tsquery;
pub(crate) mod tsvector;
pub(crate) mod txid;
mod type_metadata;
#[cfg(test)]
mod type_namespace_tests;
mod types;
pub(crate) mod uuid;
mod varchar;
mod width_bucket;
#[cfg(test)]
mod write_prepare_tests;
mod xml_mapping;
mod zone_call;

pub use bind::Column;
pub(crate) use engine::CatalogDelta;
pub use engine::{Catalog, Output, SelectSnapshot};
pub use prepared::PreparedStatement;
pub use relation::SearchPath;
pub use settings::Settings;
pub use transaction::{Database, Session};
pub(crate) type Notice = SqlError;
pub use types::{BindingContext, EvaluationContext, SqlError, Type, Value};

pub fn decode_text_value(
    value: &str,
    ty: Type,
    context: EvaluationContext,
) -> Result<Value, SqlError> {
    types::cast_context(
        Value::Text(value.to_owned()),
        Type::Unknown,
        ty,
        false,
        context,
    )
}

#[cfg(test)]
pub fn run(query: &str, catalog: &mut Catalog) -> Result<Output, SqlError> {
    let statement = parser::parse_with_enums(query, catalog.enum_types())?;
    engine::execute(statement, catalog)
}

mod unaccent;
mod unaccent_functions;
mod unicode;

pub(crate) mod vector;
mod vector_cast;
mod vector_functions;
pub(crate) mod vector_type;

pub(crate) mod vector_catalog;
