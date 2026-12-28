// PostgreSQL Database Management System
// (also known as Postgres, formerly known as Postgres95)
//
// Portions Copyright (c) 1996-2026, PostgreSQL Global Development Group
//
// Portions Copyright (c) 1994, The Regents of the University of California
//
// Permission to use, copy, modify, and distribute this software and its
// documentation for any purpose, without fee, and without a written agreement
// is hereby granted, provided that the above copyright notice and this
// paragraph and the following two paragraphs appear in all copies.
//
// IN NO EVENT SHALL THE UNIVERSITY OF CALIFORNIA BE LIABLE TO ANY PARTY FOR
// DIRECT, INDIRECT, SPECIAL, INCIDENTAL, OR CONSEQUENTIAL DAMAGES, INCLUDING
// LOST PROFITS, ARISING OUT OF THE USE OF THIS SOFTWARE AND ITS
// DOCUMENTATION, EVEN IF THE UNIVERSITY OF CALIFORNIA HAS BEEN ADVISED OF THE
// POSSIBILITY OF SUCH DAMAGE.
//
// THE UNIVERSITY OF CALIFORNIA SPECIFICALLY DISCLAIMS ANY WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY
// AND FITNESS FOR A PARTICULAR PURPOSE.  THE SOFTWARE PROVIDED HEREUNDER IS
// ON AN "AS IS" BASIS, AND THE UNIVERSITY OF CALIFORNIA HAS NO OBLIGATIONS TO
// PROVIDE MAINTENANCE, SUPPORT, UPDATES, ENHANCEMENTS, OR MODIFICATIONS.
// Planner GUC descriptors from PostgreSQL 18.7 pg_settings. Strategies without
// a native implementation keep the preference without changing plan selection.
use super::Settings;
use crate::sql::{SqlError, Value};
type Preference = (&'static str, &'static str, Option<&'static str>, bool);
pub(super) const FLAGS: &[Preference] = &[
    (
        "enable_async_append",
        "Enables the planner's use of async append plans.",
        None,
        true,
    ),
    (
        "enable_bitmapscan",
        "Enables the planner's use of bitmap-scan plans.",
        None,
        true,
    ),
    (
        "enable_distinct_reordering",
        "Enables reordering of DISTINCT keys.",
        None,
        true,
    ),
    (
        "enable_gathermerge",
        "Enables the planner's use of gather merge plans.",
        None,
        true,
    ),
    (
        "enable_group_by_reordering",
        "Enables reordering of GROUP BY keys.",
        None,
        true,
    ),
    (
        "enable_hashagg",
        "Enables the planner's use of hashed aggregation plans.",
        None,
        true,
    ),
    (
        "enable_hashjoin",
        "Enables the planner's use of hash join plans.",
        None,
        true,
    ),
    (
        "enable_incremental_sort",
        "Enables the planner's use of incremental sort steps.",
        None,
        true,
    ),
    (
        "enable_indexonlyscan",
        "Enables the planner's use of index-only-scan plans.",
        None,
        true,
    ),
    (
        "enable_indexscan",
        "Enables the planner's use of index-scan plans.",
        None,
        true,
    ),
    (
        "enable_material",
        "Enables the planner's use of materialization.",
        None,
        true,
    ),
    (
        "enable_memoize",
        "Enables the planner's use of memoization.",
        None,
        true,
    ),
    (
        "enable_mergejoin",
        "Enables the planner's use of merge join plans.",
        None,
        true,
    ),
    (
        "enable_nestloop",
        "Enables the planner's use of nested-loop join plans.",
        None,
        true,
    ),
    (
        "enable_parallel_append",
        "Enables the planner's use of parallel append plans.",
        None,
        true,
    ),
    (
        "enable_parallel_hash",
        "Enables the planner's use of parallel hash plans.",
        None,
        true,
    ),
    (
        "enable_partition_pruning",
        "Enables plan-time and execution-time partition pruning.",
        Some(
            "Allows the query planner and executor to compare partition bounds to conditions in the query to determine which partitions must be scanned.",
        ),
        true,
    ),
    (
        "enable_partitionwise_aggregate",
        "Enables partitionwise aggregation and grouping.",
        None,
        false,
    ),
    (
        "enable_partitionwise_join",
        "Enables partitionwise join.",
        None,
        false,
    ),
    (
        "enable_presorted_aggregate",
        "Enables the planner's ability to produce plans that provide presorted input for ORDER BY / DISTINCT aggregate functions.",
        Some(
            "Allows the query planner to build plans that provide presorted input for aggregate functions with an ORDER BY / DISTINCT clause.  When disabled, implicit sorts are always performed during execution.",
        ),
        true,
    ),
    (
        "enable_self_join_elimination",
        "Enables removal of unique self-joins.",
        None,
        true,
    ),
    (
        "enable_seqscan",
        "Enables the planner's use of sequential-scan plans.",
        None,
        true,
    ),
    (
        "enable_sort",
        "Enables the planner's use of explicit sort steps.",
        None,
        true,
    ),
    (
        "enable_tidscan",
        "Enables the planner's use of TID scan plans.",
        None,
        true,
    ),
];

pub(super) fn preference(name: &str) -> Option<&'static Preference> {
    FLAGS.iter().find(|flag| flag.0 == name)
}
impl Settings {
    pub(in crate::sql) fn planner_rows(
        &self,
        defaults: &Settings,
    ) -> Result<Vec<Vec<Value>>, SqlError> {
        let text = |s: &str| Value::Text(s.into());
        FLAGS
            .iter()
            .map(|&(name, short, extra, on)| {
                let value = self.get(name)?.1;
                let reset = defaults.get(name)?.1;
                let source = if value == reset { "default" } else { "session" };
                Ok(vec![
                    text(name),
                    Value::Text(value),
                    Value::Null,
                    text("Query Tuning / Planner Method Configuration"),
                    text(short),
                    extra.map_or(Value::Null, text),
                    text("user"),
                    text("bool"),
                    text(source),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    text(if on { "on" } else { "off" }),
                    Value::Text(reset),
                    Value::Null,
                    Value::Null,
                    Value::Bool(false),
                ])
            })
            .collect()
    }
}
