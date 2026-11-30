require 'pg'
require 'json'

conn = PG.connect(host: '127.0.0.1', port: Integer(ARGV.fetch(0)), user: 'tester', dbname: 'postgres', sslmode: 'disable', gssencmode: 'disable', connect_timeout: 3)
conn.exec('CREATE TABLE write_probe (n int, big bigint, flag bool, label text)').clear
cases = [
  ['inferred_targets', 'INSERT INTO write_probe VALUES ($1, $2, $3, $4)', [], [1, 2, true, 'label']],
  ['fixed_targets', 'INSERT INTO write_probe VALUES ($1, $2, $3, $4)', [23, 20, 16, 25], [1, 2, true, 'label']],
  ['text_to_int', 'INSERT INTO write_probe (n) VALUES ($1)', [25], ['1']],
  ['bool_to_int', 'INSERT INTO write_probe (n) VALUES ($1)', [16], [true]],
  ['int_to_bool', 'INSERT INTO write_probe (flag) VALUES ($1)', [23], [1]],
  ['text_to_bool', 'INSERT INTO write_probe (flag) VALUES ($1)', [25], ['true']],
  ['int4_to_int8', 'INSERT INTO write_probe (big) VALUES ($1)', [23], [1]],
  ['int8_to_int4', 'INSERT INTO write_probe (n) VALUES ($1)', [20], [1]],
  ['int8_overflow', 'INSERT INTO write_probe (n) VALUES ($1)', [20], [2_147_483_648]],
  ['int_to_text', 'INSERT INTO write_probe (label) VALUES ($1)', [23], [42]],
  ['bool_to_text', 'INSERT INTO write_probe (label) VALUES ($1)', [16], [true]],
  ['unknown_literals', "INSERT INTO write_probe VALUES ('1', '2', 'yes', 'label')", [], []],
  ['bad_unknown_literal', "INSERT INTO write_probe (n) VALUES ('invalid')", [], []],
  ['bad_text_cast_runtime', "INSERT INTO write_probe (n) VALUES ('invalid'::text::int)", [], []],
  ['reordered', 'INSERT INTO write_probe (label, n) VALUES ($1, $2)', [], ['label', 3]],
  ['implicit_trailing_default', 'INSERT INTO write_probe VALUES ($1)', [], [4]],
  ['explicit_missing_value', 'INSERT INTO write_probe (n, big) VALUES ($1)', [], [4]],
  ['too_many_values', 'INSERT INTO write_probe (n) VALUES ($1, $2)', [], [1, 2]],
  ['unequal_rows', 'INSERT INTO write_probe (n, big) VALUES (1, 2), (3)', [], []],
  ['duplicate_target', 'INSERT INTO write_probe (n, n) VALUES (1, 2)', [], []],
  ['missing_target', 'INSERT INTO write_probe (absent) VALUES (1)', [], []],
  ['multirow_params', 'INSERT INTO write_probe (n) VALUES ($1), ($2)', [], [5, 6]],
  ['shared_parameter_different_targets', 'INSERT INTO write_probe (n, label) VALUES ($1, $1)', [], [7]],
  ['earlier_runtime_later_binding', "INSERT INTO write_probe (n) VALUES ('invalid'::text::int), (missing)", [], []],
  ['later_runtime_atomic', "INSERT INTO write_probe (n) VALUES (1), ('invalid'::text::int)", [], []],
  ['parameter_runtime_atomic', 'INSERT INTO write_probe (n) VALUES (1), ($1::int)', [25], ['invalid']],
]
records = []
cases.each_with_index do |(name, sql, types, values), index|
  conn.exec('TRUNCATE write_probe').clear
  item = {name: name, sql: sql, declared_oids: types, phase: 'prepare'}
  begin
    conn.prepare("write_#{index}", sql, types).clear
    item[:rows_after_prepare] = conn.exec('SELECT * FROM write_probe').values
    raise 'preparation mutated table' unless item[:rows_after_prepare].empty?
    item[:phase] = 'describe'
    conn.describe_prepared("write_#{index}") do |r|
      item[:parameters] = r.nparams.times.map { |n| r.paramtype(n) }
      item[:fields] = r.fields
    end
    item[:phase] = 'execute'
    conn.exec_prepared("write_#{index}", values) { |r| item[:command] = r.cmd_status }
    item[:status] = 'passed'
  rescue PG::Error => e
    item[:status] = 'error'
    item[:sqlstate] = e.result&.error_field(PG::Result::PG_DIAG_SQLSTATE)
    item[:message] = e.result&.error_field(PG::Result::PG_DIAG_MESSAGE_PRIMARY)
    item[:detail] = e.result&.error_field(PG::Result::PG_DIAG_MESSAGE_DETAIL)
    item[:position] = e.result&.error_field(PG::Result::PG_DIAG_STATEMENT_POSITION)
  end
  item[:rows_after] = conn.exec('SELECT * FROM write_probe ORDER BY n, big, flag, label').values
  records << item
end

utilities = [
  ['create', 'CREATE TABLE prepared_utility (n int)'],
  ['create_existing', 'CREATE TABLE prepared_utility (n int)'],
  ['drop', 'DROP TABLE prepared_utility'],
  ['drop_absent', 'DROP TABLE prepared_utility'],
  ['begin', 'BEGIN'],
  ['rollback', 'ROLLBACK'],
]
utilities.each_with_index do |(name, sql), index|
  item = {name: name, sql: sql, phase: 'prepare', state_before: conn.transaction_status,
          table_before: conn.exec("SELECT to_regclass('prepared_utility')::text").values}
  begin
    conn.prepare("utility_#{index}", sql).clear
    item[:state_after_prepare] = conn.transaction_status
    item[:table_after_prepare] = conn.exec("SELECT to_regclass('prepared_utility')::text").values
    item[:phase] = 'describe'
    conn.describe_prepared("utility_#{index}") { |r| item[:fields] = r.fields }
    item[:phase] = 'execute'
    conn.exec_prepared("utility_#{index}") { |r| item[:command] = r.cmd_status }
    item[:status] = 'passed'
  rescue PG::Error => e
    item[:status] = 'error'
    item[:sqlstate] = e.result&.error_field(PG::Result::PG_DIAG_SQLSTATE)
    item[:message] = e.result&.error_field(PG::Result::PG_DIAG_MESSAGE_PRIMARY)
  end
  item[:state_after] = conn.transaction_status
  item[:table_after] = conn.exec("SELECT to_regclass('prepared_utility')::text").values
  records << item
end
puts JSON.pretty_generate({ruby: RUBY_VERSION, pg: PG::VERSION, libpq: PG.library_version, server_version: conn.server_version, cases: records})
conn.finish
