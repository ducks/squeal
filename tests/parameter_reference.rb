require 'pg'
require 'json'

conn = PG.connect(host: '127.0.0.1', port: Integer(ARGV.fetch(0)), user: 'tester', dbname: 'postgres', sslmode: 'disable', gssencmode: 'disable', connect_timeout: 3)
cases = [
  ['bare', 'SELECT $1', [23], [7]],
  ['cast', 'SELECT $1::bigint', [23], [7]],
  ['unused', 'SELECT 1', [23, 25], [7, nil]],
  ['unused_bad_int', 'SELECT 1 LIMIT 0', [23], ['2147483648']],
  ['missing_value', 'SELECT $1', [23], []],
  ['extra_value', 'SELECT $1', [23], [1, 2]],
  ['zero', 'SELECT $0', [23], []],
  ['leading_zero', 'SELECT $01', [23], [7]],
  ['overflow', 'SELECT $2147483648', [23], []],
  ['junk', 'SELECT $1abc', [23], []],
  ['identity_same', 'SELECT DISTINCT $1 ORDER BY $1', [23], [7]],
  ['identity_different', 'SELECT DISTINCT $1 ORDER BY $2', [23, 23], [7, 7]],
  ['identity_literal', 'SELECT DISTINCT $1 ORDER BY 1::int', [23], [1]],
  ['limit_param', 'SELECT 9 LIMIT $1', [20], [1]],
  ['null_param', 'SELECT $1', [16], [nil]],
]
records = []
cases.each_with_index do |(name, sql, types, values), index|
  item = {name: name, sql: sql, declared_oids: types, phase: 'prepare'}
  begin
    conn.prepare("probe_#{index}", sql, types).clear
    item[:phase] = 'describe'
    conn.describe_prepared("probe_#{index}") do |r|
      item[:parameters] = r.nparams.times.map { |n| r.paramtype(n) }
      item[:fields] = r.fields
      item[:types] = r.nfields.times.map { |n| r.ftype(n) }
    end
    item[:phase] = 'execute'
    conn.exec_prepared("probe_#{index}", values) { |r| item[:rows] = r.values }
    item[:status] = 'passed'
  rescue PG::Error => e
    item[:status] = 'error'
    item[:sqlstate] = e.result&.error_field(PG::Result::PG_DIAG_SQLSTATE)
    item[:message] = e.result&.error_field(PG::Result::PG_DIAG_MESSAGE_PRIMARY)
    item[:position] = e.result&.error_field(PG::Result::PG_DIAG_STATEMENT_POSITION)
  end
  records << item
end
puts JSON.pretty_generate({ruby: RUBY_VERSION, pg: PG::VERSION, libpq: PG.library_version, server_version: conn.server_version, cases: records})
conn.finish
