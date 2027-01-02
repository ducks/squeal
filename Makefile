.PHONY: check test lint fetch-upstream build-reference test-reference test-wire test-extended-wire test-named-wire test-ruby-client diagnose-ruby-client test-sql test-upstream test-transactions test-storage bench-storage install-hooks release

check:
	python3 scripts/check-specs.py

fetch-upstream:
	python3 scripts/fetch-upstream.py

build-reference: fetch-upstream
	python3 scripts/build-reference.py

.PHONY: test-hstore-codecs
test-hstore-codecs:
	python3 tests/hstore_codec_reference.py > .cache/hstore-codec-reference.json
	SQUEAL_HSTORE_REFERENCE=.cache/hstore-codec-reference.json cargo test --bin squeal postgres_codec_contract -- --ignored
	cargo test --bin squeal hstore

.PHONY: test-unaccent-primitives
test-unaccent-primitives:
	python3 tests/unaccent_reference.py > .cache/unaccent-reference.json
	SQUEAL_UNACCENT_REFERENCE=.cache/unaccent-reference.json cargo test --bin squeal postgres_unaccent_contract -- --ignored
	cargo test --bin squeal unaccent

.PHONY: test-trigram-primitives
test-trigram-primitives:
	python3 tests/trigram_reference.py > .cache/trigram-reference.json
	SQUEAL_TRIGRAM_REFERENCE=.cache/trigram-reference.json cargo test --bin squeal postgres_trigram_contract -- --ignored
	cargo test --bin squeal trigram

.PHONY: test-float4
test-float4:
	cargo build --bin squeal
	python3 tests/float4_cases.py
	python3 tests/float4_storage.py

.PHONY: test-vector-primitives
test-vector-primitives:
	python3 tests/vector_reference.py > .cache/vector-reference.json
	SQUEAL_VECTOR_REFERENCE=.cache/vector-reference.json cargo test --bin squeal postgres_vector_primitives_contract -- --ignored
	cargo test --bin squeal vector::tests

.PHONY: test-vector-extension-reference
test-vector-extension-reference:
	python3 tests/vector_extension_reference.py

.PHONY: test-trigger-body
.PHONY: test-view-reference
.PHONY: test-grouped-joins
.PHONY: test-scalar-array
.PHONY: test-array-constructors
.PHONY: test-wide-joins
.PHONY: test-view-queries
.PHONY: test-view-ddl
.PHONY: test-view-reads
.PHONY: test-view-join-reference
test-view-join-reference:
	cargo build --bin squeal
	python3 tests/view_join_reference.py

.PHONY: test-view-join-boundaries
test-view-join-boundaries:
	cargo build --bin squeal
	python3 tests/view_join_boundaries.py

.PHONY: test-view-join-volatile
.PHONY: test-primary-key-reference
test-primary-key-reference:
	python3 tests/primary_key_reference.py

.PHONY: test-primary-keys
test-primary-keys:
	cargo build --bin squeal
	python3 tests/primary_keys.py

.PHONY: test-brin
test-brin:
	cargo build --bin squeal
	python3 tests/brin.py
	python3 tests/brin_integer.py
	python3 tests/composite_or.py
	python3 tests/row_filter_membership.py
	python3 tests/brin_maintenance.py
	python3 tests/brin_reindex.py
	python3 tests/reindex_btree.py
	python3 tests/brin_expression.py
	python3 tests/fillfactor_updates.py
	python3 tests/brin_heap_plans.py
	python3 tests/brin_analyze.py
	python3 tests/unnest_ordinality.py
	python3 tests/with_insert.py
	python3 tests/brin_minmax.py
	python3 tests/brin_multi.py
	python3 tests/brin_inclusion.py
	python3 tests/brin_widening.py
	python3 tests/brin_filters.py
	python3 tests/brin_inputs.py
	python3 tests/check_names.py
	python3 tests/check_function.py

.PHONY: test-unique-indexes
test-unique-indexes:
	cargo build --bin squeal
	python3 tests/unique_indexes.py
	python3 tests/gin_array_columns.py
	python3 tests/gin_pending.py
	python3 tests/gin_description.py
	python3 tests/dynamic_return.py
	python3 tests/gin_array_bitmap.py
	python3 tests/gin_fuzzy.py
	python3 tests/bitmap_json.py
	python3 tests/conflict_batch.py
	python3 tests/conflict_alias.py
	python3 tests/conflict_explain.py
	python3 tests/conflict_exists.py
	python3 tests/row_assignment.py
	python3 tests/unique_pattern.py
	python3 tests/insert_arity.py
	python3 tests/insert_subquery.py
	python3 tests/insert_paths.py
	python3 tests/insert_series.py
	python3 tests/series_widening.py
	python3 tests/lower_unique.py
	python3 tests/lower_ordinary.py
	python3 tests/md5_unique.py
	python3 tests/date_unique.py
	python3 tests/coalesce_unique.py
	python3 tests/char_length.py
	python3 tests/text_like.py
	python3 tests/index_predicate_text.py
	python3 tests/field_index.py
	python3 tests/date_btree.py
	python3 tests/date_input_order.py
	python3 tests/timestamp_input.py
	python3 tests/relative_dates.py
	python3 tests/timestamp_at_zone.py
	python3 tests/at_local.py
	python3 tests/expression_plans.py
	python3 tests/extended_zones.py
	python3 tests/ancient_zones.py
	python3 tests/zoned_trunc.py
	python3 tests/zoned_parts.py
	python3 tests/zoned_constructor.py
	python3 tests/zoned_format.py
	python3 tests/fixed_timezone.py
	python3 tests/session_sleep.py
	python3 tests/jsonb_field_text.py
	python3 tests/jsonb_btree.py
	python3 tests/expression_index_storage.py
	python3 tests/text_left.py
	python3 tests/left_btree.py

.PHONY: test-partial-result-reference
test-partial-result-reference:
	python3 tests/partial_result_reference.py

.PHONY: test-partial-results
test-partial-results:
	cargo build --bin squeal
	PYTHONPATH=tests python3 -c 'import json; from partial_result_reference import check; print(json.dumps(check(native=True), indent=2))'

test-view-join-volatile:
	cargo build --bin squeal
	python3 tests/view_join_volatile.py

test-view-reads:
	cargo build --bin squeal
	python3 tests/view_reads.py

test-view-ddl:
	cargo build --bin squeal
	python3 tests/view_ddl.py

test-view-queries:
	cargo build --bin squeal
	python3 tests/view_queries.py

test-wide-joins:
	cargo build --bin squeal
	python3 tests/wide_joins.py

test-array-constructors:
	cargo build --bin squeal
	python3 tests/array_constructors.py
	python3 tests/multirange_arrays.py
	python3 tests/custom_multirange_arrays.py

test-scalar-array:
	cargo build --bin squeal
	python3 tests/scalar_array.py

test-grouped-joins:
	cargo build --bin squeal
	python3 tests/grouped_joins.py

test-view-reference:
	python3 tests/view_reference.py

.PHONY: test-routines
.PHONY: test-default-storage-settings
.PHONY: test-relation-comments
test-relation-comments:
	cargo build --bin squeal
	python3 tests/relation_comments.py
	python3 tests/relation_comments_storage.py

test-default-storage-settings:
	cargo build --bin squeal
	python3 tests/default_storage_settings.py

.PHONY: test-type-discovery
test-type-discovery:
	cargo build --bin squeal
	python3 tests/type_discovery.py
	python3 tests/discovery_arrays.py
	python3 tests/discovery_ranges.py
	python3 tests/discovery_bits.py
	python3 tests/discovery_geometry.py
	python3 tests/point_direction.py
	python3 tests/discovery_address_money.py
	python3 tests/discovery_clock.py
	python3 tests/discovery_scalar_arrays.py
	python3 tests/catalog_vectors.py
	python3 tests/information_domains.py

.PHONY: test-pg-class
test-pg-class:
	cargo build --bin squeal
	python3 tests/pg_class.py

.PHONY: test-foreign-keys
test-foreign-keys:
	cargo build --bin squeal
	python3 tests/foreign_keys.py
	python3 tests/foreign_key_storage.py

test-routines:
	cargo build --bin squeal
	python3 tests/routine_integration.py
	python3 tests/dynamic_scalar.py
	python3 tests/range_polymorphism.py
	python3 tests/multirange_polymorphism.py
	python3 tests/range_outputs.py
	python3 tests/trigger_writes.py
	python3 tests/routine_storage.py

test-trigger-body:
	python3 tests/trigger_body.py

.PHONY: test-dollar-strings
test-dollar-strings:
	cargo build --bin squeal
	python3 tests/dollar_strings.py

.PHONY: test-function-trigger-reference
test-function-trigger-reference:
	python3 tests/function_trigger_reference.py

.PHONY: test-vector
test-vector:
	cargo build --bin squeal
	python3 tests/vector_integration.py
	python3 tests/vector_storage.py

.PHONY: test-unaccent
test-unaccent:
	cargo build --bin squeal
	python3 tests/unaccent_integration.py
	python3 tests/unaccent_storage.py

.PHONY: test-pg-trgm
test-pg-trgm:
	cargo build --bin squeal
	python3 tests/pg_trgm_integration.py
	python3 tests/pg_trgm_storage.py

test-reference:
	cargo build
	python3 tests/reference_runner.py

test-wire:
	cargo build --bin squeal
	python3 tests/wire_server.py

test-extended-wire:
	cargo build --bin squeal
	python3 tests/extended_wire.py

test-named-wire:
	cargo build --bin squeal
	python3 tests/named_wire.py

.PHONY: test-settings-wire
test-settings-wire:
	cargo build --bin squeal
	python3 tests/settings_wire.py
	python3 tests/disabled_timeout.py
	python3 tests/lock_timeout.py
	python3 tests/idle_transaction_timeout.py
	python3 tests/transaction_timeout_contract.py
	python3 tests/client_encoding.py
	python3 tests/set_config.py
	python3 tests/search_path.py
	python3 tests/check_function_bodies.py
	python3 tests/xmloption.py
	python3 tests/row_security.py

test-ruby-client:
	cargo build --bin squeal
	python3 tests/ruby_client_probe.py

.PHONY: test-activerecord
test-activerecord:
	cargo build --bin squeal
	python3 tests/activerecord_probe.py --operations

diagnose-ruby-client:
	cargo build --bin squeal
	python3 tests/ruby_client_probe.py --diagnostic

test-sql:
	cargo build --bin squeal
	python3 tests/sql_differential.py

test-transactions:
	cargo build --bin squeal
	python3 tests/transaction_isolation.py
	python3 tests/transactions.py

.PHONY: test-legacy-halfvec
test-legacy-halfvec:
	cargo build --bin squeal
	python3 tests/legacy_halfvec_storage.py

test-storage:
	cargo build --bin squeal
	cargo build --bin squeal --features fault-injection --target-dir target/faults
	python3 tests/storage.py
	python3 tests/preallocated_storage.py
	python3 tests/current_timestamp_storage.py
	python3 tests/numeric_storage.py
	python3 tests/float4_storage.py
	python3 tests/check_storage.py
	python3 tests/wide_storage.py
	python3 tests/tsvector_storage.py
	python3 tests/uuid_storage.py
	python3 tests/numeric_typmod_storage.py
	python3 tests/random_uuid_storage.py
	python3 tests/int4range_storage.py
	python3 tests/enum_storage.py
	python3 tests/halfvec_storage.py
	python3 tests/vector_storage.py
	python3 tests/legacy_halfvec_storage.py
	python3 tests/catalog_capacity_storage.py
	python3 tests/pg_trgm_storage.py
	python3 tests/unaccent_storage.py
	python3 tests/routine_storage.py
	python3 tests/foreign_key_storage.py
	python3 tests/relation_comments_storage.py

.PHONY: build-pgvector-reference test-halfvec
build-pgvector-reference:
	python3 scripts/build-pgvector-reference.py

test-halfvec: build-pgvector-reference
	cargo build --bin squeal
	python3 tests/halfvec_cases.py

bench-storage:
	cargo build --release --bin squeal
	python3 scripts/bench-storage.py

.PHONY: bench-compare
bench-compare:
	cargo build --release --bin squeal
	python3 scripts/bench-compare.py

CORE_REFERENCE ?= .cache/reference
CORE_TIMEOUT ?= 1500
UPSTREAM_RUN = cargo run -- run --reference-build "$(CORE_REFERENCE)" --timeout-secs 600

.PHONY: test-standalone test-standalone-reference test-core test-upstream-sql
test-standalone:
	cargo build
	$(UPSTREAM_RUN) --engine squeal --server target/debug/squeal --profile standalone

test-standalone-reference:
	$(UPSTREAM_RUN) --engine reference --profile standalone

test-core:
	cargo build
	$(UPSTREAM_RUN) --engine squeal --server target/debug/squeal --profile core-diagnostic

.PHONY: test-setup test-core-release test-standalone-release
test-standalone-release:
	cargo build --release
	target/release/squeal-regress run --reference-build "$(CORE_REFERENCE)" --timeout-secs 600 --engine squeal --server target/release/squeal --profile standalone

test-setup:
	cargo build --release
	target/release/squeal-regress run --reference-build "$(CORE_REFERENCE)" --timeout-secs 600 --engine squeal --server target/release/squeal --profile test_setup

test-core-release:
	cargo build --release
	target/release/squeal-regress run --reference-build "$(CORE_REFERENCE)" --timeout-secs $(CORE_TIMEOUT) --engine squeal --server target/release/squeal --profile core-diagnostic

.PHONY: test-numeric-ranges
test-numeric-ranges:
	cargo build --bin squeal
	python3 tests/width_bucket.py
	python3 tests/table_union.py
	python3 tests/values_functions.py
	python3 tests/partial_index_scan.py
	python3 tests/name_index_guards.py
	python3 tests/partial_index_only.py
	python3 tests/partial_bitmap.py
	python3 tests/lock_rows_plan.py
	python3 tests/fetch_ties.py
	python3 tests/fetch_view.py
	python3 tests/correlated_page.py
	python3 tests/indexed_ties.py
	python3 tests/series_targets.py
	python3 tests/ordered_project_set.py
	python3 tests/explain_project_set.py
	python3 tests/sequence_projection.py
	python3 tests/explain_sequence_projection.py
	python3 tests/explain_floating_casts.py
	python3 tests/ordered_sum.py
	python3 tests/explain_ordered_sum.py
	python3 tests/temporary_set_queries.py
	python3 tests/update_source_filter.py
	python3 tests/temporary_like.py
	python3 tests/create_table_options.py
	python3 tests/partition_collations.py
	python3 tests/partition_leaf_requirements.py
	python3 tests/partition_check_merge.py
	python3 tests/partition_local_columns.py
	python3 tests/partition_inherited_defaults.py
	python3 tests/partition_key_comparators.py
	python3 tests/partition_overlap.py
	python3 tests/temporary_partitions.py
	python3 tests/mixed_hash_partitions.py
	python3 tests/range_bound_expressions.py
	python3 tests/typed_list_bounds.py
	python3 tests/list_bound_expressions.py
	python3 tests/partition_key_domains.py
	python3 tests/partition_row_pruning.py
	python3 tests/partition_row_type.py
	python3 tests/partition_sql_key.py
	python3 tests/partition_ordering.py
	python3 tests/range_substring.py
	python3 tests/partition_btree_classes.py
	python3 tests/partition_expression_checks.py
	python3 tests/partition_sql_functions.py
	python3 tests/partitioned_window_sum.py
	python3 tests/cube_groups.py
	python3 tests/window_set_output.py
	python3 tests/unordered_windows.py
	python3 tests/unnest_operators.py
	python3 tests/unnest_catalog.py
	python3 tests/constant_set_order.py
	python3 tests/distinct_set_output.py
	python3 tests/distinct_set_keys.py
	python3 tests/quantified_membership.py
	python3 tests/empty_project_set.py
	python3 tests/post_group_series.py
	python3 tests/series_group_keys.py
	python3 tests/integer_function_targets.py
	python3 tests/nested_series.py
	python3 tests/series_expressions.py
	python3 tests/series_contexts.py
	python3 tests/explain_nested_series.py
	python3 tests/explain_series_expressions.py
	python3 tests/btree_analyze.py
	python3 tests/scan_filter_order.py
	python3 tests/values_subqueries.py
	python3 tests/row_membership.py
	python3 tests/lateral_stars.py
	python3 tests/lateral_values.py
	python3 tests/numeric_infinity.py
	python3 tests/numeric_input.py
	python3 tests/number_format.py
	python3 tests/decimal_arithmetic.py
	python3 tests/numeric_logarithms.py
	python3 tests/numeric_exp.py
	python3 tests/numeric_powers.py
	python3 tests/numeric_functions.py
	python3 tests/large_decimals.py
	python3 tests/numeric_series.py
	python3 tests/timestamp_series.py
	python3 tests/zoned_series.py
	python3 tests/numeric_aggregates.py
	python3 tests/parallel_workers_option.py
	python3 tests/range_operators.py
	python3 tests/range_plans.py
	python3 tests/int4multirange.py
	python3 tests/text_multirange.py
	python3 tests/custom_multiranges.py
	python3 tests/multirange_subtypes.py
	python3 tests/multirange_names.py
	python3 tests/multirange_schema.py
	python3 tests/multirange_unnest.py
	python3 tests/vector_expansion.py
	python3 tests/multirange_storage.py
	python3 tests/numeric_multirange_bounds.py
	python3 tests/int4multirange_storage.py
	python3 tests/range_aggregates.py
	python3 tests/gist_ranges.py
	python3 tests/range_expression_index.py
	python3 tests/range_exclusion.py
	python3 tests/numrange_indexes.py

test-upstream-sql: test-numeric-ranges
	python3 tests/regress_module.py
	python3 tests/reverse_name.py
	python3 tests/array_coercion.py
	python3 tests/overpaid_record.py
	python3 tests/row_returning_sql.py
	python3 tests/routine_column_types.py
	python3 tests/row_filter_functions.py
	python3 tests/row_target_projection.py
	python3 tests/row_filter_names.py
	python3 tests/whole_row_functions.py
	python3 tests/nested_row_functions.py
	python3 tests/relation_row_casts.py
	python3 tests/scalar_filter_functions.py
	python3 tests/raw_text.py
	python3 tests/wide_characters.py
	python3 tests/scalar_blocks.py
	python3 tests/catalog_foreign_keys.py
	python3 tests/catalog_link_data.py
	python3 tests/bootstrap_triggers.py
	python3 tests/catalog_links.py
	python3 tests/base_comparisons.py
	python3 tests/routine_languages.py
	python3 tests/aggregate_catalog.py
	python3 tests/catalog_descriptions.py
	python3 tests/conversion_catalog.py
	python3 tests/conversion_ddl.py
	python3 tests/sequence_publication.py
	python3 tests/command_ids.py
	python3 tests/numerology.py
	python3 tests/parallel_writes.py
	python3 tests/point_spgist.py
	python3 tests/positioned_update.py
	python3 tests/predicate_locks.py
	python3 tests/spatial_rescan.py
	python3 tests/sql_prepare.py
	python3 tests/cursor_composite.py
	python3 tests/starts_with.py
	python3 tests/point_window.py
	python3 tests/point_include.py
	python3 tests/point_spgist_scans.py
	python3 tests/point_rescan.py
	python3 tests/radix_range.py
	python3 tests/kd_points.py
	python3 tests/array_prefix.py
	python3 tests/cluster_ties.py
	python3 tests/heap_copy.py
	python3 tests/union_stream.py
	python3 tests/merge_counts.py
	python3 tests/worker_cap.py
	python3 tests/uuid_series.py
	python3 tests/temp_cluster.py
	python3 tests/array_slice.py
	python3 tests/ordered_set.py
	python3 tests/large_order.py
	python3 tests/trigger_description.py
	python3 tests/index_ddl.py
	python3 tests/index_effects.py
	python3 tests/joint_bitmap.py
	python3 tests/bitmap_cost.py
	python3 tests/partition_ordinality.py
	python3 tests/reindex_description.py
	python3 tests/bitmap_input.py
	python3 tests/parameter_or.py
	python3 tests/oid_join.py
	python3 tests/mixed_drop.py
	python3 tests/temp_schema_reindex.py
	python3 tests/reindex_messages.py
	python3 tests/mcv_statistics.py
	python3 tests/reindex_tree.py
	python3 tests/index_depend.py
	python3 tests/temp_reindex.py
	python3 tests/temp_snapshot.py
	python3 tests/temp_namespace.py
	python3 tests/partition_depend.py
	python3 tests/reindex_exclusion.py
	python3 tests/reindex_storage.py
	python3 tests/reindex_references.py
	python3 tests/reindex_check.py
	python3 tests/format_query.py
	python3 tests/format_ctas.py
	python3 tests/ddl_loop.py
	python3 tests/temp_cascade.py
	python3 tests/plan_mode.py
	python3 tests/execute_plan.py
	python3 tests/prepared_path.py
	python3 tests/temp_replan.py
	python3 tests/list_detach.py
	python3 tests/scoped_columns.py
	python3 tests/prepared_sequence.py
	python3 tests/temp_sequence.py
	python3 tests/local_sql.py
	python3 tests/return_from.py
	python3 tests/temp_view_inputs.py
	python3 tests/text_spgist.py
	python3 tests/tid_join.py
	python3 tests/tid_probes.py
	python3 tests/txid.py
	python3 tests/discard_select.py
	python3 tests/index_build_txid.py
	python3 tests/varchar_domains.py
	python3 tests/box_regression.py
	python3 tests/catalog_sanity.py
	python3 tests/ctid.py
	python3 tests/current_tid.py
	python3 tests/full_join_conditions.py
	python3 tests/hash_partitions.py
	python3 tests/hash_routing.py
	python3 tests/nested_hash.py
	python3 tests/materialized_views.py
	python3 tests/mixed_joins.py
	python3 tests/partition_keys.py
	python3 tests/tuple_range.py
	python3 tests/returning_loop.py
	python3 tests/dynamic_select.py
	python3 tests/conditional_drop.py
	python3 tests/adopt_index.py
	python3 tests/index_if_absent.py
	python3 tests/invalid_unique.py
	python3 tests/absolute_integer_index.py
	python3 tests/constant_predicate.py
	python3 tests/collated_predicate.py
	python3 tests/boolean_text_rewrite.py
	python3 tests/reindex_catalog.py
	python3 tests/cluster_marks.py
	python3 tests/index_comments.py
	python3 tests/name_predicates.py
	python3 tests/drop_signatures.py
	python3 tests/procedures.py
	python3 tests/sql_procedures.py
	python3 tests/routine_discovery.py
	python3 tests/procedure_outputs.py
	python3 tests/procedure_arguments.py
	python3 tests/atomic_procedures.py
	python3 tests/alter_routine.py
	python3 tests/procedure_acls.py
	python3 tests/procedure_rows.py
	python3 tests/catalog_drops.py
	python3 tests/search_drops.py
	python3 tests/search_config.py
	python3 tests/search_dictionary.py
	python3 tests/dictionary_lexize.py
	python3 tests/ispell_lexemes.py
	python3 tests/hunspell_flags.py
	python3 tests/dictionary_compounds.py
	python3 tests/synonym_lexemes.py
	python3 tests/thesaurus_lexemes.py
	python3 tests/configuration_mappings.py
	python3 tests/mapped_vectors.py
	python3 tests/mapped_queries.py
	python3 tests/phrase_conversion.py
	python3 tests/large_object_pages.py
	python3 tests/large_object_fragments.py
	python3 tests/large_object_descriptors.py
	python3 tests/large_object_metadata.py
	python3 tests/large_object_fastpath.py
	python3 tests/transaction_read_only.py
	python3 tests/large_object_files.py
	python3 tests/anonymous_file_errors.py
	python3 tests/scalar_range_expression.py
	python3 tests/redundant_update.py
	python3 tests/attach_range.py
	python3 tests/dropped_columns.py
	python3 tests/partition_checks.py
	python3 tests/trigger_assignment.py
	python3 tests/character_list.py
	python3 tests/returning_constant.py
	python3 tests/returning_whole.py
	python3 tests/returning_tableoid.py
	python3 tests/coalesce_arbiter.py
	python3 tests/bigint_coalesce.py
	python3 tests/drop_columns.py
	python3 tests/update_transition.py
	python3 tests/trigger_query_loop.py
	python3 tests/unique_only.py
	python3 tests/replace_column.py
	python3 tests/view_check_option.py
	python3 tests/view_insert.py
	python3 tests/integer_implication.py
	python3 tests/partial_arbiter.py
	python3 tests/conflict_binding.py
	python3 tests/constraint_conflict.py
	python3 tests/conflict_heap_order.py
	python3 tests/conflict_layout.py
	python3 tests/unique_attach.py
	python3 tests/integer_list.py
	python3 tests/unique_partition.py
	python3 tests/partition_leaf_scan.py
	python3 tests/partition_conflict.py
	python3 tests/insert_visibility.py
	python3 tests/writable_insert.py
	python3 tests/insert_cte.py
	python3 tests/absolute_range.py
	python3 tests/list_offset.py
	python3 tests/copy_stream.py
	python3 tests/partition_privileges.py
	python3 tests/partition_alter.py
	python3 tests/text_range.py
	python3 tests/polygon_operators.py
	python3 tests/box_subscript.py
	python3 tests/reg_aliases.py
	python3 tests/role_attributes.py
	python3 tests/role_passwords.py
	python3 tests/spatial_rank.py
	python3 tests/temp_ctas.py
	python3 tests/tid_ranges.py
	python3 tests/unlogged_tables.py
	python3 tests/create_cast.py
	python3 tests/base_int_storage.py
	python3 tests/base_dependencies.py
	python3 tests/implicit_shell.py
	python3 tests/type_options.py
	python3 tests/base_composite.py
	python3 tests/binary_composite.py
	python3 tests/composite_comments.py
	python3 tests/empty_composite.py
	python3 tests/base_typmods.py
	python3 tests/temp_base_types.py
	python3 tests/base_input_checks.py
	python3 tests/base_row_input.py
	python3 tests/point_widget.py
	python3 tests/routine_base_modifiers.py
	python3 tests/varchar_base.py
	python3 tests/varchar_lower.py
	python3 tests/type_support.py
	python3 tests/base_domains.py
	python3 tests/text_domain_checks.py
	python3 tests/temp_domains.py
	python3 tests/missing_unary.py
	python3 tests/local_composites.py
	python3 tests/temp_buffers.py
	python3 tests/base_storage.py
	python3 tests/base_dependents.py
	python3 tests/varchar_binary.py
	python3 tests/result_column_type.py
	python3 tests/fixed_io.py
	python3 tests/boolean_io.py
	python3 tests/enum_lifecycle.py
	python3 tests/schema_roles.py
	python3 tests/schema_elements.py
	python3 tests/inline_foreign_keys.py
	python3 tests/text_foreign_keys.py
	python3 tests/enum_functions.py
	python3 tests/enum_domains.py
	python3 tests/range_domains.py
	python3 tests/multirange_domains.py
	python3 tests/domain_range_subtype.py
	python3 tests/point_regression.py
	python3 tests/bit_regression.py
	python3 tests/psql_policies.py
	python3 tests/publication_catalogs.py
	python3 tests/text_regression.py
	python3 tests/operator_links.py
	python3 tests/operator_kinds.py
	python3 tests/float4_arithmetic.py
	python3 tests/values_cte.py
	python3 tests/hash_indexes.py
	python3 tests/index_sort_memory.py
	python3 tests/truncate_checkpoint.py
	python3 tests/predicate_plans.py
	python3 tests/alter_not_null.py
	python3 tests/money_operators.py
	python3 tests/ordered_lag.py
	python3 tests/ordered_aggregates.py
	python3 tests/uuid_functions.py
	python3 tests/select_distinct_on.py
	python3 tests/int8_regression.py
	python3 tests/advisory_locks.py
	python3 tests/case_queries.py
	python3 tests/domain_functions.py
	python3 tests/int_array_domains.py
	python3 tests/container_domains.py
	python3 tests/int_domain.py
	python3 tests/domain_equality.py
	python3 tests/sql_cursors.py
	python3 tests/vacuum_parallel.py
	python3 tests/maintain_every.py
	python3 tests/aborted_subtransactions.py
	python3 tests/login_events.py
	python3 tests/bitmap_ops.py
	python3 tests/bitmap_count_join.py
	python3 tests/ordered_intersections.py
	python3 tests/bitmap_array.py
	python3 tests/security_labels.py
	python3 tests/psql_crosstab.py
	python3 tests/md5_function.py
	python3 tests/oid_input.py
	python3 tests/geometry_lines.py
	python3 tests/point_regions.py
	python3 tests/path.py
	python3 tests/euc_kr.py
	python3 tests/bytea_position.py
	python3 tests/byte_functions.py
	python3 tests/string_overlay.py
	python3 tests/integer_radix.py
	python3 tests/split_part.py
	python3 tests/string_chars.py
	python3 tests/expression_compat.py
	python3 tests/geometry_circles.py
	python3 tests/distance_sort.py
	python3 tests/parse_ident.py
	python3 tests/synchronous_commit.py
	python3 tests/mac_addresses.py
	python3 tests/numa.py
	python3 tests/unicode_sql.py
	python3 tests/sql_character.py
	python3 tests/temp_tables.py
	python3 tests/vacuum.py
	python3 tests/inheritance.py
	python3 tests/inherited_scans.py
	python3 tests/query_errors.py
	python3 tests/inherited_columns.py
	python3 tests/relation_rename.py
	python3 tests/scoped_alter_target.py
	python3 tests/table_like.py
	python3 tests/drop_tables.py
	python3 tests/analyze.py
	python3 tests/schema_grants.py
	python3 tests/sql_functions.py
	python3 tests/sql_return.py
	python3 tests/sql_recursion.py
	python3 tests/anyelement.py
	python3 tests/init_privs.py
	python3 tests/tid.py
	python3 tests/integer_arithmetic.py
	python3 tests/integer_format.py
	python3 tests/integer_series.py
	python3 tests/explain_series.py
	python3 tests/jit_cost.py
	python3 tests/distinct_limit.py
	python3 tests/distinct_plan.py
	python3 tests/distinct_count.py
	python3 tests/distinct_routines.py
	python3 tests/parallel_distinct.py
	python3 tests/pg_lsn.py
	python3 tests/time_extract.py
	python3 tests/timestamp_format.py
	python3 tests/date_constructors.py
	python3 tests/timestamp_bins.py
	python3 tests/time_input.py
	python3 tests/time_zones.py
	python3 tests/relation_visibility.py
	python3 tests/type_visibility.py
	python3 tests/type_metadata.py
	python3 tests/type_sanity.py
	python3 tests/attribute_layout.py
	python3 tests/companion_catalog.py
	python3 tests/relation_details.py
	python3 tests/identity_generated.py
	python3 tests/table_plans.py
	python3 tests/regtype_enums.py
	python3 tests/enum_add_value.py
	python3 tests/correlated_scalars.py
	python3 tests/scalar_order.py
	python3 tests/numeric_or_filter.py
	python3 tests/correlated_integer.py
	python3 tests/correlated_where.py
	python3 tests/correlated_exists.py
	python3 tests/regtype_arrays.py
	python3 tests/partition_lookup.py
	python3 tests/partition_constraints.py
	python3 tests/builtin_signatures.py
	python3 tests/comma_equijoin.py
	python3 tests/planner_settings.py
	python3 tests/row_comparisons.py
	python3 tests/constraint_catalog.py
	python3 tests/bpchar_like.py
	python3 tests/text_pattern_comparison.py
	python3 tests/btree_like.py
	python3 tests/index_opclasses.py
	python3 tests/index_expression_types.py
	python3 tests/btree_dedup.py
	python3 tests/concat_unique.py
	python3 tests/partitioned_persistence.py
	python3 tests/filenode_lookups.py
	python3 tests/reindex_btree_storage.py
	python3 tests/format_array_aggregates.py
	python3 tests/column_compression_query.py
	python3 tests/drop_if_many.py
	python3 tests/main_storage.py
	python3 tests/like_storage.py
	python3 tests/inherited_storage.py
	python3 tests/inherited_compression_query.py
	python3 tests/like_compression.py
	python3 tests/like_descriptors.py
	python3 tests/no_inherit_definitions.py
	python3 tests/constraint_comments.py
	python3 tests/like_index_comments.py
	python3 tests/default_statistics.py
	python3 tests/like_constraint_comments.py
	python3 tests/like_statistics.py
	python3 tests/access_methods.py
	python3 tests/method_description.py
	python3 tests/scoped_statistics.py
	python3 tests/foreign_like.py
	python3 tests/cascade_wrapper.py
	python3 tests/catalog_shadow.py
	python3 tests/alter_method.py
	python3 tests/materialized_method.py
	python3 tests/invalid_using.py
	python3 tests/heap_using.py
	python3 tests/case_collation.py
	python3 tests/regclass_concat.py
	python3 tests/default_method.py
	python3 tests/toast_method.py
	python3 tests/gist_alias.py
	python3 tests/gist_box_class.py
	python3 tests/heap_aliases.py
	python3 tests/foreign_partition_parent.py
	python3 tests/foreign_validator.py
	python3 tests/check_varchar.py
	python3 tests/foreign_options.py
	python3 tests/text_statistics.py
	python3 tests/expression_statistics.py
	python3 tests/field_statistics.py
	python3 tests/cross_unnest.py
	python3 tests/ordered_names.py
	python3 tests/statistics_comments.py
	python3 tests/check_length.py
	python3 tests/like_btree.py
	python3 tests/inherit_compression.py
	python3 tests/check_enforcement.py
	python3 tests/merge_inherited_checks.py
	python3 tests/check_not_valid.py
	python3 tests/inherited_definitions.py
	python3 tests/column_compression.py
	python3 tests/wide_heap_columns.py
	python3 tests/alter_compression.py
	python3 tests/materialized_column_aliases.py
	python3 tests/attach_hash_bound.py
	python3 tests/insert_target_location.py
	python3 tests/insert_set_targets.py
	python3 tests/table_oid_options.py
	python3 tests/ctas_storage_options.py
	python3 tests/empty_integer_varchar.py
	python3 tests/unique_statistics.py
	python3 tests/unique_analyze.py
	python3 tests/division_index.py
	python3 tests/default_clause_errors.py
	python3 tests/series_array_routine.py
	python3 tests/collated_index.py
	python3 tests/unknown_column_types.py
	python3 tests/unique_order.py
	python3 tests/boolean_prefix.py
	python3 tests/timetz.py
	python3 tests/time_now.py
	python3 tests/integer_gcd_lcm.py
	python3 tests/group_by.py
	python3 tests/derived_tables.py
	python3 tests/catalog_oid_indexes.py
	python3 tests/in_subqueries.py
	python3 tests/catalog_vectors.py
	python3 tests/join_using.py
	python3 tests/simple_batch.py
	python3 tests/copy_stdout.py
	python3 tests/json_encoding.py
	python3 tests/unicode_diagnostics.py
	python3 tests/jsonpath_encoding.py
	python3 tests/jsonpath_grammar.py
	python3 tests/date_extract.py
	python3 tests/timestamp_fields.py
	python3 tests/timestamp_age.py
	python3 tests/zoned_age_epoch.py
	python3 tests/interval_fields.py
	python3 tests/interval_operators.py
	python3 tests/interval_arithmetic.py
	python3 tests/interval_btree.py
	python3 tests/interval_aggregates.py
	python3 tests/interval_justify.py
	python3 tests/interval_qualifiers.py
	python3 tests/standard_intervals.py
	python3 tests/iso_interval_input.py
	python3 tests/make_interval.py
	python3 tests/interval_parts.py
	python3 tests/interval_clock.py
	python3 tests/cross_join.py
	python3 tests/lateral_input_info.py
	python3 tests/dbsize.py
	python3 tests/copy_encoding_conversion.py
	python3 tests/serial_delete.py
	python3 tests/deferred_primary.py
	python3 tests/psql_pipeline.py
	python3 tests/disabled_timeout.py
	python3 tests/optional_regex.py
	python3 tests/substring_similar.py
	python3 tests/row_values.py
	python3 tests/row_fields.py
	python3 tests/escape_strings.py
	python3 tests/string_continuation.py
	python3 tests/legacy_strings.py
	python3 tests/string_ends.py
	python3 tests/tablespaces.py
	python3 tests/hash_opclasses.py
	python3 tests/base_hash_class.py
	python3 tests/user_ranges.py
	python3 tests/range_subtypes.py
	python3 tests/composite_ranges.py
	python3 tests/composite_text.py
	python3 tests/rowtype_alter.py
	python3 tests/function_arg_defaults.py
	python3 tests/atomic_scalar.py
	python3 tests/composite_append.py
	python3 tests/composite_change.py
	python3 tests/domain_null.py
	python3 tests/domain_row_default.py
	python3 tests/rowtype_columns.py
	python3 tests/composite_checks.py
	python3 tests/row_defaults.py
	python3 tests/row_check_casts.py
	python3 tests/composite_mismatch.py
	python3 tests/range_opclass.py
	python3 tests/async_notify.py
	python3 tests/create_table_as.py
	python3 tests/copy_directory.py
	python3 tests/copy_csv.py
	python3 tests/copy_export.py
	python3 tests/copy_returning.py
	python3 tests/row_trigger_events.py
	python3 tests/write_rules.py
	python3 tests/insert_rules.py
	python3 tests/recursive_insert.py
	python3 tests/whole_row.py
	python3 tests/replica_identity.py
	python3 tests/replica_constraints.py
	python3 tests/not_valid_not_null.py
	python3 tests/catalog_acl_arrays.py
	python3 tests/default_privileges.py
	python3 tests/type_ownership.py
	python3 tests/multirange_owner.py
	python3 tests/partition_tree.py
	python3 tests/deep_partitions.py
	python3 tests/cursor_memory.py
	python3 tests/double_casts.py
	python3 tests/float_math.py
	python3 tests/float_values.py
	python3 tests/planner_catalog.py
	python3 tests/routine_indexes.py
	python3 tests/btree_constant_functions.py
	python3 tests/routine_maintenance.py
	python3 tests/runtime_stats.py
	python3 tests/timezone_views.py
	python3 tests/aggregate_filter.py
	python3 tests/boolean_aggregates.py
	python3 tests/constant_values.py
	python3 tests/regclass_in.py
	python3 tests/values_joins.py
	python3 tests/database_acls.py
	python3 tests/database_owners.py
	python3 tests/drop_owned.py
	python3 tests/held_cursors.py
	python3 tests/role_search_path.py
	python3 tests/server_views.py
	python3 tests/table_grants.py
	python3 tests/xml_mapping.py
	python3 tests/group_plans.py
	python3 tests/group_views.py
	python3 tests/recursive_view_locks.py
	python3 tests/named_relations.py
	python3 tests/ctas_diagnostics.py
	python3 tests/syntax_diagnostics.py
	python3 tests/aggregate_ddl_errors.py
	python3 tests/aggregate_ddl.py
	python3 tests/scoped_ctas.py
	python3 tests/ctas_functions.py
	python3 tests/sql_void_select.py
	python3 tests/dynamic_temp.py
	python3 tests/hash_functions.py
	python3 tests/relation_locks.py
	python3 tests/temp_locks.py
	python3 tests/view_subqueries.py
	python3 tests/temp_keys.py
	python3 tests/heap_options.py
	python3 tests/plain_heap.py
	python3 tests/toast_catalog.py
	python3 tests/toast_indexes.py
	python3 tests/external_storage.py
	python3 tests/btree_options.py
	python3 tests/catalog_options.py
	python3 tests/vacuum_truncate.py
	python3 tests/inet_operators.py
	python3 tests/inet_indexes.py
	python3 tests/role_membership.py
	python3 tests/owned_relations.py
	python3 tests/typed_tables.py
	python3 tests/covering_scan.py
	python3 tests/btree_ordered_scan.py
	python3 tests/btree_in.py
	python3 tests/index_attribute.py
	python3 tests/index_statistics.py
	python3 tests/index_column_options.py
	python3 tests/rewrite_unique.py
	python3 tests/spatial_payloads.py
	python3 tests/builtin_collations.py
	python3 tests/xid.py
	python3 tests/range_routing.py
	python3 tests/portal_startup.py
	python3 tests/gist_include.py
	python3 tests/drop_indexes.py
	python3 tests/drop_temp_commit.py
	python3 tests/bit_length.py
	python3 tests/temp_foreign_keys.py
	python3 tests/temp_partitions.py
	python3 tests/prepare_temp.py
	python3 tests/temp_path_order.py
	python3 tests/local_schema.py
	python3 tests/temp_routines.py
	python3 tests/temp_operators.py
	python3 tests/gist_series.py
	python3 tests/gist_distance_order.py
	python3 tests/gist_regions.py
	python3 tests/gist_nearest.py
	python3 tests/gist_options.py
	python3 tests/tsvector_gist.py
	python3 tests/spatial_null.py
	python3 tests/lateral_spatial.py
	python3 tests/gist_multi.py
	python3 tests/gist_numrange.py
	python3 tests/gist_circle.py
	python3 tests/index_maintenance.py
	python3 tests/column_rewrite.py
	python3 tests/comma_joins.py
	python3 tests/aclitem_input.py
	python3 tests/gist_exclusion.py
	python3 tests/operator_ddl.py
	python3 tests/drop_operator_errors.py
	python3 tests/create_operator.py
	python3 tests/base_operators.py
	python3 tests/unique_include.py
	python3 tests/covering_constraints.py
	python3 tests/copy_encoding.py
	python3 tests/copy_roundtrip.py
	python3 tests/copy_match.py
	python3 tests/copy_temp.py
	python3 tests/copy_temp_roundtrip.py
	python3 tests/copy_data_scratch.py
	python3 tests/copy_binary_export.py
	python3 tests/copy_binary_import.py
	python3 tests/copy_progress.py
	python3 tests/client_legacy_encoding.py
	python3 tests/sum.py

test-upstream:
	cargo build
	cargo run -- run --engine squeal --server target/debug/squeal --profile boolean

test: check
	cargo test
	python3 -m unittest discover -s tests -p 'test_*.py'

lint: check
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings
	git diff --check

install-hooks:
	git config core.hooksPath .githooks

release: check
	python3 scripts/release.py

.PHONY: test-transaction-timeout-reference
test-transaction-timeout-reference:
	python3 tests/transaction_timeout_reference.py

.PHONY: test-search-path-reference
test-search-path-reference:
	python3 tests/search_path_reference.py

.PHONY: test-schemas
test-schemas:
	cargo build --bin squeal
	python3 tests/schemas.py

.PHONY: test-column-catalogs
test-column-catalogs:
	cargo build --bin squeal
	python3 tests/collation_catalog.py
	python3 tests/column_functions.py
	python3 tests/column_catalogs.py

.PHONY: test-index-catalog
test-index-catalog:
	cargo build --bin squeal
	python3 tests/vector_comparisons.py
	python3 tests/array_position.py
	python3 tests/index_catalog.py
	python3 tests/index_properties.py
	python3 tests/index_discovery.py

.PHONY: test-tag-counts
test-tag-counts:
	cargo build --bin squeal
	python3 tests/union.py
	python3 tests/group_by.py
	python3 tests/sum.py
	python3 tests/tag_counts.py

.PHONY: test-tag-visibility
test-tag-visibility:
	cargo build --bin squeal
	python3 tests/in_subqueries.py
	python3 tests/derived_tables.py
	python3 tests/catalog_oid_indexes.py
	python3 tests/catalog_vectors.py
	python3 tests/join_using.py
	python3 tests/simple_batch.py
	python3 tests/copy_stdout.py
	python3 tests/tag_visibility.py

.PHONY: test-topic-queries
test-topic-queries:
	cargo build --bin squeal
	python3 tests/sum.py
	python3 tests/epoch_interval.py
	python3 tests/random_order.py
	python3 tests/recursive_cte.py
	python3 tests/distinct_from.py
	python3 tests/topic_links.py

.PHONY: test-browser-queries
test-browser-queries: test-wire
	python3 tests/insert_returning.py
	python3 tests/function_call.py
	python3 tests/union.py
	python3 tests/lower_text.py

.PHONY: test-row-mutations
test-row-mutations:
	cargo build --bin squeal
	python3 tests/update.py
	python3 tests/delete_rows.py
	python3 tests/row_mutations.py

.PHONY: test-login-queries
test-login-queries:
	cargo build --bin squeal
	python3 tests/login_queries.py

.PHONY: test-search-tags
test-search-tags:
	cargo build --bin squeal
	python3 tests/search_fields.py
	python3 tests/search_vector.py
	python3 tests/search_addresses.py
	python3 tests/signed_in_tags.py

.PHONY: test-query-match
test-query-match:
	cargo build --bin squeal
	python3 tests/query_type.py
	python3 tests/query_regex.py
	python3 tests/regexp_replacements.py
	python3 tests/regexp_count.py
	python3 tests/regexp_matches.py
	python3 tests/regex_compat.py
	python3 tests/query_rank.py
	python3 tests/query_match.py
	python3 tests/text_like.py

.PHONY: test-topic-ranking
test-topic-ranking:
	cargo build --bin squeal
	python3 tests/simple_case.py
	python3 tests/row_number.py
	python3 tests/numeric_product.py
	python3 tests/topic_ranking.py
