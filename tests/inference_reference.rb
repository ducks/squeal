require 'pg'
require 'json'

conn = PG.connect(host: '127.0.0.1', port: Integer(ARGV.fetch(0)), user: 'tester', dbname: 'postgres', sslmode: 'disable', gssencmode: 'disable', connect_timeout: 3)
cases = [
  ['bare', 'SELECT $1', [], ['hello']],
  ['bare_zero_oid', 'SELECT $1', [0], ['hello']],
  ['bare_then_cast', 'SELECT $1, $1::int', [], [7]],
  ['cast_then_bare', 'SELECT $1::int, $1', [], [7]],
  ['casts_int_text', 'SELECT $1::int, $1::text', [], [7]],
  ['casts_text_int', 'SELECT $1::text, $1::int', [], ['7']],
  ['is_null', 'SELECT $1 IS NULL', [], [nil]],
  ['is_null_then_cast', 'SELECT $1 IS NULL, $1::int', [], [7]],
  ['cast_then_is_null', 'SELECT $1::int, $1 IS NULL', [], [7]],
  ['gap', 'SELECT $2::int', [], [nil, 7]],
  ['typed_gap', 'SELECT $2::int', [25], [nil, 7]],
  ['unused_unknown', 'SELECT 1', [0], [nil]],
  ['compare_int', 'SELECT $1 = 1', [], [1]],
  ['compare_both', 'SELECT $1 = $2', [], ['a', 'a']],
  ['where', 'SELECT 1 WHERE $1', [], [true]],
  ['and', 'SELECT $1 AND $2', [], [true, false]],
  ['coalesce_int', 'SELECT COALESCE($1, 1)', [], [nil]],
  ['coalesce_both', 'SELECT COALESCE($1, $2)', [], [nil, 'x']],
  ['case', 'SELECT CASE WHEN $1 THEN $2 ELSE 3 END', [], [true, 7]],
  ['case_unknown', 'SELECT CASE WHEN true THEN $1 ELSE $2 END', [], ['x', 'y']],
  ['nullif_int', 'SELECT NULLIF($1, 1)', [], [1]],
  ['greatest_int', 'SELECT GREATEST($1, 1)', [], [3]],
  ['least_both', 'SELECT LEAST($1, $2)', [], ['a', 'b']],
  ['limit', 'SELECT 1 LIMIT $1', [], [1]],
  ['projection_then_limit', 'SELECT $1 LIMIT $1', [], [1]],
  ['distinct_then_limit', 'SELECT DISTINCT $1 LIMIT $1', [], [1]],
  ['order_then_limit', 'SELECT $1 ORDER BY $1 LIMIT $1', [], [1]],
  ['distinct_order', 'SELECT DISTINCT $1 ORDER BY $1', [], ['x']],
  ['comparison_conflict', 'SELECT $1 = 1, $1 = true', [], [1]],
  ['is_true', 'SELECT $1 IS TRUE', [], [true]],
  ['nested_references', 'SELECT COALESCE($1, $1::int)', [], [1]],
  ['conflict_unknown_nodes', 'SELECT CASE WHEN $1 IS NULL THEN $1::int ELSE $1::text END', [], [1]],
]
records = []
cases.each_with_index do |(name, sql, types, values), index|
  item = {name: name, sql: sql, declared_oids: types, phase: 'prepare'}
  begin
    conn.prepare("inference_#{index}", sql, types).clear
    item[:phase] = 'describe'
    conn.describe_prepared("inference_#{index}") do |r|
      item[:parameters] = r.nparams.times.map { |n| r.paramtype(n) }
      item[:fields] = r.fields
      item[:types] = r.nfields.times.map { |n| r.ftype(n) }
    end
    item[:phase] = 'execute'
    conn.exec_prepared("inference_#{index}", values) { |r| item[:rows] = r.values }
    item[:status] = 'passed'
  rescue PG::Error => e
    item[:status] = 'error'
    item[:sqlstate] = e.result&.error_field(PG::Result::PG_DIAG_SQLSTATE)
    item[:message] = e.result&.error_field(PG::Result::PG_DIAG_MESSAGE_PRIMARY)
    item[:detail] = e.result&.error_field(PG::Result::PG_DIAG_MESSAGE_DETAIL)
    item[:position] = e.result&.error_field(PG::Result::PG_DIAG_STATEMENT_POSITION)
  end
  records << item
end
puts JSON.pretty_generate({ruby: RUBY_VERSION, pg: PG::VERSION, libpq: PG.library_version, server_version: conn.server_version, cases: records})
conn.finish
