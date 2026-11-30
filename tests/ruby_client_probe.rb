# Real ruby-pg operations. No SQL substitution for parameterized calls.
require 'json'
require 'pg'

report = {
  ruby_version: RUBY_VERSION,
  pg_version: PG::VERSION,
  libpq_version: PG.library_version,
  probes: []
}
port = Integer(ARGV.fetch(0))
raise 'invalid loopback port' unless (1..65_535).cover?(port)

def connect(port)
  PG.connect(host: '127.0.0.1', port: port, user: 'tester', dbname: 'postgres',
             connect_timeout: 3, sslmode: 'disable', gssencmode: 'disable')
end

def rows(connection, query)
  connection.exec(query) do |result|
    { fields: result.fields, types: result.nfields.times.map { |n| result.ftype(n) },
      values: result.values, command: result.cmd_status }
  end
end

def check_error(connection, query, code)
  begin
    connection.exec(query).clear
  rescue PG::Error => error
    actual = error.result&.error_field(PG::Result::PG_DIAG_SQLSTATE)
    raise "expected SQLSTATE #{code}, got #{actual.inspect}" unless actual == code
    return actual
  end
  raise "query unexpectedly succeeded: #{query}"
end

connection = nil
begin
  connection = connect(port)
  report[:server_version] = connection.server_version
  connection.exec('CREATE TABLE ruby_probe (n int, label text, enabled bool)').clear
  connection.exec("INSERT INTO ruby_probe VALUES (2, 'two', true), (1, NULL, false)").clear
  selected = rows(connection, 'SELECT n, label, enabled FROM ruby_probe ORDER BY n')
  expected = { fields: %w[n label enabled], types: [23, 25, 16],
               values: [['1', nil, 'f'], ['2', 'two', 't']], command: 'SELECT 2' }
  raise "simple result mismatch: #{selected.inspect}" unless selected == expected
  raise 'UTF-8 result mismatch' unless rows(connection, "SELECT 'café 東京'::text")[:values] == [['café 東京']]
  report[:probes] << { name: 'simple_query_typed_null_rows', status: 'passed', result: selected }

  connection.exec('BEGIN').clear
  connection.exec("INSERT INTO ruby_probe VALUES (3, 'rollback', true)").clear
  raise 'not in transaction' unless connection.transaction_status == PG::PQTRANS_INTRANS
  connection.exec('ROLLBACK').clear
  raise 'rollback changed rows' unless rows(connection, 'SELECT n, label, enabled FROM ruby_probe ORDER BY n') == expected
  connection.exec('BEGIN').clear
  connection.exec("INSERT INTO ruby_probe VALUES (4, 'commit', true)").clear
  connection.exec('COMMIT').clear
  raise 'commit missing row' unless rows(connection, 'SELECT n FROM ruby_probe WHERE n = 4')[:values] == [['4']]
  report[:probes] << { name: 'commit_and_rollback', status: 'passed' }

  connection.exec('BEGIN').clear
  connection.exec("INSERT INTO ruby_probe VALUES (5, 'aborted', true)").clear
  check_error(connection, 'SELECT absent FROM ruby_probe', '42703')
  raise 'missing failed transaction state' unless connection.transaction_status == PG::PQTRANS_INERROR
  check_error(connection, 'SELECT 1', '25P02')
  connection.exec('ROLLBACK').clear
  raise 'failed transaction leaked row' unless rows(connection, 'SELECT n FROM ruby_probe WHERE n = 5')[:values].empty?
  check_error(connection, 'SELECT absent FROM ruby_probe', '42703')
  raise 'simple-query recovery failed' unless rows(connection, 'SELECT 1')[:values] == [['1']]
  connection.exec('DROP TABLE ruby_probe').clear
  report[:probes] << { name: 'sql_error_and_transaction_recovery', status: 'passed' }

  connection.exec_params('SELECT $1::int AS n, $2::text AS label', [7, nil]) do |result|
    raise 'parameter result mismatch' unless result.values == [['7', nil]] && result.fields == %w[n label] &&
                                               result.ftype(0) == 23 && result.ftype(1) == 25
  end
  report[:probes] << { name: 'extended_exec_params', status: 'passed' }

  connection.exec_params('SELECT $1::bool, $2::int, $3::bigint, $4::text',
                         ['true', '-42', '2147483648', 'café 東京']) do |result|
    raise 'text parameter mismatch' unless result.values == [['t', '-42', '2147483648', 'café 東京']]
  end
  binary = [{ value: [2].pack('C'), type: 16, format: 1 },
            { value: [-42].pack('l>'), type: 23, format: 1 },
            { value: [2147483648].pack('q>'), type: 20, format: 1 },
            { value: 'café'.b, type: 25, format: 1 }]
  connection.exec_params('SELECT $1, $2, $3, $4', binary, 1) do |result|
    expected_binary = [[1].pack('C'), [-42].pack('l>'), [2147483648].pack('q>'), 'café'.b]
    raise 'binary parameter mismatch' unless result.values == [expected_binary]
    raise 'binary result format mismatch' unless result.nfields.times.all? { |i| result.fformat(i) == 1 }
  end
  report[:probes] << { name: 'extended_text_and_binary_types', status: 'passed' }

  connection.exec_params('CREATE TABLE ruby_extended (n int, label text)', []).clear
  connection.exec_params('BEGIN', []).clear
  connection.exec_params('INSERT INTO ruby_extended VALUES ($1, $2)', [9, "literal'; SELECT 1; café"]).clear
  connection.exec_params('ROLLBACK', []).clear
  raise 'extended rollback leaked rows' unless rows(connection, 'SELECT * FROM ruby_extended')[:values].empty?
  connection.exec_params('INSERT INTO ruby_extended VALUES ($1, $2)', [10, 'committed']).clear
  raise 'extended implicit commit missing' unless rows(connection, 'SELECT n FROM ruby_extended')[:values] == [['10']]
  connection.exec_params('BEGIN', []).clear
  begin
    connection.exec_params('SELECT $1::int', ['invalid']).clear
    raise 'bad parameter unexpectedly succeeded'
  rescue PG::Error => error
    raise 'wrong parameter error' unless error.result&.error_field(PG::Result::PG_DIAG_SQLSTATE) == '22P02'
  end
  raise 'missing extended failed state' unless connection.transaction_status == PG::PQTRANS_INERROR
  connection.exec_params('ROLLBACK', []).clear
  connection.exec_params('SELECT $1::int', [11]) do |result|
    raise 'same connection did not recover' unless result.values == [['11']]
  end
  connection.exec_params('DROP TABLE ruby_extended', []).clear
  report[:probes] << { name: 'extended_transactions_and_same_connection_recovery', status: 'passed' }
  connection.prepare('ruby_reused', 'SELECT $1::int AS n, $2::text AS label').clear
  [[12, 'first'], [13, 'second']].each do |n, label|
    connection.exec_prepared('ruby_reused', [n, label]) do |result|
      raise 'named parameter mismatch' unless result.values == [[n.to_s, label]]
    end
    raise 'simple query between named calls failed' unless rows(connection, 'SELECT 1')[:values] == [['1']]
  end
  begin
    connection.prepare('ruby_reused', 'SELECT 2').clear
    raise 'duplicate prepared name unexpectedly succeeded'
  rescue PG::Error => error
    raise 'wrong duplicate name error' unless error.result&.error_field(PG::Result::PG_DIAG_SQLSTATE) == '42P05'
  end
  connection.exec_prepared('ruby_reused', [14, nil]) do |result|
    raise 'duplicate replaced original statement' unless result.values == [['14', nil]]
  end
  connection.exec('CREATE TABLE ruby_named (n int)').clear
  connection.prepare('ruby_insert', 'INSERT INTO ruby_named VALUES ($1)').clear
  connection.exec('BEGIN').clear
  connection.exec_prepared('ruby_insert', [15]).clear
  connection.exec('ROLLBACK').clear
  raise 'named insert escaped rollback' unless rows(connection, 'SELECT * FROM ruby_named')[:values].empty?
  connection.exec_prepared('ruby_insert', [16]).clear
  raise 'named insert did not commit' unless rows(connection, 'SELECT * FROM ruby_named')[:values] == [['16']]
  connection.exec('DROP TABLE ruby_named').clear
  begin
    connection.exec_prepared('ruby_insert', [17]).clear
    raise 'dropped named target unexpectedly succeeded'
  rescue PG::Error => error
    raise 'wrong dropped target error' unless error.result&.error_field(PG::Result::PG_DIAG_SQLSTATE) == '42P01'
  end
  raise 'named error did not recover' unless rows(connection, 'SELECT 1')[:values] == [['1']]
  report[:probes] << { name: 'named_prepare_reuse_transactions_and_revalidation', status: 'passed' }
  connection.finish unless connection.finished?
  connection = connect(port)
  raise 'server unavailable after extended probe' unless rows(connection, 'SELECT 1')[:values] == [['1']]
  report[:probes] << { name: 'fresh_connection_after_extended_probe', status: 'passed' }
  report[:qualified] = report[:probes].all? { |probe| probe[:status] == 'passed' }
rescue StandardError => error
  report[:error] = { class: error.class.name, message: error.message }
  report[:qualified] = false
ensure
  connection.finish if connection && !connection.finished?
  puts JSON.pretty_generate(report)
end
exit(report.key?(:error) ? 2 : 0)
