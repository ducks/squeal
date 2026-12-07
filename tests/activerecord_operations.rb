require 'json'
require 'active_record'
require 'pg'

def sqlstate(error)
  current = error
  while current
    result = current.respond_to?(:result) ? current.result : nil
    return result.error_field(PG::Result::PG_DIAG_SQLSTATE) if result
    current = current.cause
  end
  nil
end

def expect(actual, expected, context)
  raise "#{context}: expected #{expected.inspect}, got #{actual.inspect}" unless actual == expected
end

def read_rows(connection, sql, expected, binds = [], prepare: false)
  result = connection.exec_query(sql, 'operations_read', binds, prepare: prepare)
  expect(result.rows, expected, 'raw typed rows')
  expect(result.cast_values, expected, 'cast values')
  {columns: result.columns, rows: result.rows, cast_values: result.cast_values,
   classes: result.rows.map { |row| row.map { |value| value.class.name } }}
end

def read_binary_rows(connection, sql, expected, binds = [], prepare: false)
  result = connection.exec_query(sql, 'operations_binary_read', binds, prepare: prepare)
  raw = expected.map { |id, data| [id, data.nil? ? nil : "\\x#{data.unpack1('H*')}"] }
  expect(result.rows, raw, 'raw bytea text rows')
  expect(result.cast_values, expected, 'decoded bytea rows')
  result.rows
end

report = {ruby: RUBY_VERSION, active_record: ActiveRecord.version.to_s,
          pg: PG::VERSION, libpq: PG.library_version, queries: [], outcomes: {},
          phase: 'establish_connection'}
subscriber = ActiveSupport::Notifications.subscribe('sql.active_record') do |*args|
  payload = args.last
  report[:queries] << {sql: payload[:sql], name: payload[:name],
                       exception: payload[:exception], statement_name: payload[:statement_name],
                       sqlstate: sqlstate(payload[:exception_object])}
end

begin
  ActiveRecord::Base.establish_connection(adapter: 'postgresql', host: '127.0.0.1',
    port: Integer(ARGV.fetch(0)), username: 'tester', database: 'postgres',
    connect_timeout: 3, sslmode: 'disable', gssencmode: 'disable')
  ActiveRecord::Base.connection_pool.with_connection do |connection|
    report[:phase] = 'setup'
    connection.execute('CREATE TABLE adapter_rows (id int, wide bigint, label text, enabled bool)')
    original_connection = connection.raw_connection
    original_backend_pid = original_connection.backend_pid
    connection.execute("INSERT INTO adapter_rows VALUES (1, 9223372036854775807, '東京', true), (2, -9223372036854775808, NULL, false), (3, NULL, '', NULL)")
    initial = [[1, 9223372036854775807, '東京', true],
               [2, -9223372036854775808, nil, false], [3, nil, '', nil]]
    columns = %w[id wide label enabled]
    projection = 'SELECT id, wide, label, enabled FROM adapter_rows'
    prepared_sql = "#{projection} WHERE id = $1"
    ids_sql = 'SELECT id, label FROM adapter_rows ORDER BY id'
    read_ids = lambda do |expected|
      result = connection.exec_query(ids_sql, 'operations_ids')
      expect(result.rows.map(&:first), expected, 'visible IDs')
      result.rows
    end
    read_prepared = lambda do |id, expected|
      bind = ActiveRecord::Relation::QueryAttribute.new('id', id, ActiveRecord::Type::Integer.new)
      read_rows(connection, prepared_sql, expected, [bind], prepare: true)
    end

    report[:phase] = 'typed_reads'
    connection.execute('CREATE TABLE adapter_bounded_strings (n smallint, label varchar(3))')
    connection.execute("INSERT INTO adapter_bounded_strings VALUES (-32768, 'é東京'), (32767, 'abcdef'::varchar(3)), (NULL, NULL)")
    report[:outcomes][:bounded_strings] = read_rows(connection,
      'SELECT n, label FROM adapter_bounded_strings ORDER BY n',
      [[-32768, 'é東京'], [32767, 'abc'], [nil, nil]])
    connection.execute('DROP TABLE adapter_bounded_strings')
    connection.execute('CREATE TABLE adapter_timestamps (id int, observed_at timestamp(6), rounded_at timestamp(0))')
    connection.execute("INSERT INTO adapter_timestamps VALUES (1, '2026-12-02 19:54:59.826539', '1999-12-31 23:59:59.5'), (2, NULL, NULL)")
    observed_at = Time.utc(2026, 12, 2, 19, 54, 59, 826539)
    rounded_at = Time.utc(1999, 12, 31, 23, 59, 59)
    report[:outcomes][:timestamp_rows] = read_rows(connection,
      'SELECT id, observed_at, rounded_at FROM adapter_timestamps ORDER BY id',
      [[1, observed_at, rounded_at], [2, nil, nil]])
    timestamp_sql = 'SELECT id, observed_at FROM adapter_timestamps WHERE observed_at = $1'
    report[:outcomes][:timestamp_prepared_reuse] = [observed_at, observed_at + Rational(1, 1_000_000), observed_at].map do |value|
      bind = ActiveRecord::Relation::QueryAttribute.new('observed_at', value, ActiveRecord::Type::DateTime.new(precision: 6))
      expected = value == observed_at ? [[1, observed_at]] : []
      read_rows(connection, timestamp_sql, expected, [bind], prepare: true)
    end
    timestamp_names = report[:queries].select { |query| query[:sql] == timestamp_sql }.map { |query| query[:statement_name] }
    raise 'timestamp reads did not reuse one named prepared statement' if timestamp_names.length != 3 || timestamp_names.any?(&:nil?) || timestamp_names.uniq.length != 1
    connection.execute('DROP TABLE adapter_timestamps')
    connection.execute('CREATE TABLE public.adapter_measurements (id int, score double precision)')
    connection.execute("INSERT INTO adapter_measurements VALUES (1, '1.25'), (2, '-0'), (3, NULL)")
    report[:outcomes][:float8_rows] = read_rows(connection,
      'SELECT id, score FROM adapter_measurements ORDER BY id',
      [[1, 1.25], [2, -0.0], [3, nil]])
    negative_zero = report[:outcomes][:float8_rows][:rows][1][1]
    expect((1.0 / negative_zero).negative?, true, 'floating-point negative zero sign')
    float8_sql = 'SELECT id, score FROM public.adapter_measurements WHERE score = $1'
    report[:outcomes][:float8_prepared_reuse] = [1.25, 2.5, 1.25].map do |value|
      bind = ActiveRecord::Relation::QueryAttribute.new('score', value, ActiveRecord::Type::Float.new)
      read_rows(connection, float8_sql, value == 1.25 ? [[1, 1.25]] : [], [bind], prepare: true)
    end
    float8_names = report[:queries].select { |query| query[:sql] == float8_sql }.map { |query| query[:statement_name] }
    raise 'float8 reads did not reuse one named prepared statement' if float8_names.length != 3 || float8_names.any?(&:nil?) || float8_names.uniq.length != 1
    connection.execute('DROP TABLE public.adapter_measurements')
    connection.execute('CREATE TABLE public.adapter_copy (id int, label text)')
    connection.raw_connection.copy_data('COPY public.adapter_copy FROM STDIN') do
      connection.raw_connection.put_copy_data("1\tfrom pg gem\n2\t\\N\n")
    end
    report[:outcomes][:copy_rows] = read_rows(connection,
      'SELECT id, label FROM adapter_copy ORDER BY id', [[1, 'from pg gem'], [2, nil]])
    connection.execute('DROP TABLE public.adapter_copy')
    connection.execute('CREATE TABLE adapter_binary (id int, data bytea)')
    bytes = (0..255).to_a.pack('C*')
    connection.execute("INSERT INTO adapter_binary VALUES (1, '\\x#{bytes.unpack1('H*')}'), (2, '\\x'), (3, NULL)")
    report[:outcomes][:bytea_raw] = read_binary_rows(connection, 'SELECT id, data FROM adapter_binary ORDER BY id', [[1, bytes], [2, ''.b], [3, nil]])
    bind = ActiveRecord::Relation::QueryAttribute.new('data', bytes, ActiveRecord::Type::Binary.new)
    read_binary_rows(connection, 'SELECT id, data FROM adapter_binary WHERE data = $1', [[1, bytes]], [bind], prepare: true)
    connection.execute('DROP TABLE adapter_binary')
    connection.execute('CREATE TABLE adapter_addresses (id int, ip inet)')
    connection.execute("INSERT INTO adapter_addresses VALUES (1, '192.0.2.1'), (2, '2001:db8::1/64'), (3, NULL)")
    addresses = connection.exec_query('SELECT id, ip FROM adapter_addresses ORDER BY id')
    expect(addresses.rows, [[1, '192.0.2.1'], [2, '2001:db8::1/64'], [3, nil]], 'raw inet values')
    expect(addresses.cast_values, [[1, IPAddr.new('192.0.2.1')], [2, IPAddr.new('2001:db8::1/64')], [3, nil]], 'decoded inet values')
    report[:outcomes][:inet_rows] = addresses.rows
    bind = ActiveRecord::Relation::QueryAttribute.new('ip', IPAddr.new('192.0.2.1'), ActiveRecord::ConnectionAdapters::PostgreSQL::OID::Inet.new)
    addresses = connection.exec_query('SELECT id, ip FROM adapter_addresses WHERE ip = $1', 'inet_read', [bind], prepare: true)
    expect(addresses.cast_values, [[1, IPAddr.new('192.0.2.1')]], 'prepared inet value')
    connection.execute('DROP TABLE adapter_addresses')

    connection.execute('CREATE TABLE adapter_dates (id int, day date)')
    connection.execute("INSERT INTO adapter_dates VALUES (1, '2026-12-05'), (2, NULL)")
    dates = connection.exec_query('SELECT id, day FROM adapter_dates ORDER BY id')
    expect(dates.rows, [[1, '2026-12-05'], [2, nil]], 'raw date values')
    expect(dates.cast_values, [[1, Date.new(2026, 12, 5)], [2, nil]], 'decoded date values')
    report[:outcomes][:date_rows] = dates.rows
    bind = ActiveRecord::Relation::QueryAttribute.new('day', Date.new(2026, 12, 5), ActiveRecord::Type::Date.new)
    dates = connection.exec_query('SELECT id, day FROM adapter_dates WHERE day = $1', 'date_read', [bind], prepare: true)
    expect(dates.cast_values, [[1, Date.new(2026, 12, 5)]], 'prepared date value')
    connection.execute('DROP TABLE adapter_dates')
    connection.execute('CREATE TABLE adapter_json (id int, document json)')
    connection.execute(%q{INSERT INTO adapter_json VALUES (1, ' {"a":1,"a":2} '), (2, 'null'), (3, NULL)})
    documents = connection.exec_query('SELECT id, document FROM adapter_json ORDER BY id')
    expect(documents.cast_values, [[1, { 'a' => 2 }], [2, nil], [3, nil]], 'decoded json values')
    report[:outcomes][:json_rows] = documents.cast_values
    json_bind = ActiveRecord::Relation::QueryAttribute.new('document', { 'nested' => [true, nil, 3] }, ActiveRecord::Type::Json.new)
    documents = connection.exec_query('SELECT $1::json AS document', 'json_read', [json_bind], prepare: true)
    expect(documents.cast_values, [{ 'nested' => [true, nil, 3] }], 'prepared json value')
    connection.execute('DROP TABLE adapter_json')
    connection.execute('CREATE TABLE adapter_jsonb (id int, document jsonb)')
    connection.execute(%q{INSERT INTO adapter_jsonb VALUES (1, '{"a":1,"a":2}'), (2, 'null'), (3, NULL)})
    documents = connection.exec_query('SELECT id, document FROM adapter_jsonb ORDER BY id')
    expect(documents.cast_values, [[1, { 'a' => 2 }], [2, nil], [3, nil]], 'decoded jsonb values')
    report[:outcomes][:jsonb_rows] = documents.cast_values
    jsonb_type = ActiveRecord::ConnectionAdapters::PostgreSQL::OID::Jsonb.new
    jsonb_bind = ActiveRecord::Relation::QueryAttribute.new('document', { 'a' => 2 }, jsonb_type)
    documents = connection.exec_query('SELECT id, document FROM adapter_jsonb WHERE document = $1', 'jsonb_filter', [jsonb_bind], prepare: true)
    expect(documents.cast_values, [[1, { 'a' => 2 }]], 'prepared jsonb equality')
    jsonb_bind = ActiveRecord::Relation::QueryAttribute.new('document', { 'nested' => [true, nil, 3], 'label' => 'é雪' }, jsonb_type)
    documents = connection.exec_query('SELECT $1::jsonb AS document', 'jsonb_read', [jsonb_bind], prepare: true)
    expect(documents.cast_values, [{ 'nested' => [true, nil, 3], 'label' => 'é雪' }], 'prepared jsonb value')
    connection.execute('DROP TABLE adapter_jsonb')
    connection.execute('CREATE TABLE adapter_arrays (id int, ids integer[], labels varchar[], addresses inet[])')
    connection.execute(%q{INSERT INTO adapter_arrays VALUES (1, '{1,NULL,-3}', '{"NULL","",hello}', '{192.0.2.1,2001:db8::1/64}'), (2, '{}', '{}', '{}'), (3, NULL, NULL, NULL)})
    arrays = connection.exec_query('SELECT id, ids, labels, addresses FROM adapter_arrays ORDER BY id')
    expect(arrays.cast_values, [[1, [1, nil, -3], ['NULL', '', 'hello'], [IPAddr.new('192.0.2.1'), IPAddr.new('2001:db8::1/64')]], [2, [], [], []], [3, nil, nil, nil]], 'decoded array values')
    report[:outcomes][:array_rows] = arrays.cast_values.map { |id, ids, labels, addresses| [id, ids, labels, addresses&.map(&:to_s)] }
    array_type = ActiveRecord::ConnectionAdapters::PostgreSQL::OID::Array.new(ActiveRecord::Type::Integer.new)
    array_bind = ActiveRecord::Relation::QueryAttribute.new('ids', [1, nil, -3], array_type)
    arrays = connection.exec_query('SELECT id, ids FROM adapter_arrays WHERE ids = $1', 'array_read', [array_bind], prepare: true)
    expect(arrays.cast_values, [[1, [1, nil, -3]]], 'prepared array values')
    connection.execute('DROP TABLE adapter_arrays')
    connection.execute("CREATE TABLE adapter_defaults (id int NOT NULL, label varchar(8) DEFAULT 'guest', document jsonb DEFAULT '{}'::jsonb)")
    id_bind = ActiveRecord::Relation::QueryAttribute.new('id', 1, ActiveRecord::Type::Integer.new)
    connection.exec_query('INSERT INTO adapter_defaults (id) VALUES ($1)', 'default_write', [id_bind], prepare: true)
    connection.execute('INSERT INTO adapter_defaults VALUES (2, NULL, DEFAULT)')
    defaults = connection.exec_query('SELECT id, label, document FROM adapter_defaults ORDER BY id')
    expect(defaults.cast_values, [[1, 'guest', {}], [2, nil, {}]], 'default and explicit NULL values')
    report[:outcomes][:default_rows] = defaults.cast_values
    connection.execute('DROP TABLE adapter_defaults')

    report[:phase] = 'sequence_defaults'
    connection.execute('CREATE SEQUENCE adapter_generated_ids START 10')
    connection.execute("CREATE TABLE adapter_generated (id bigint DEFAULT nextval('adapter_generated_ids'), label text NOT NULL)")
    generated_label = ActiveRecord::Relation::QueryAttribute.new('label', 'generated', ActiveRecord::Type::String.new)
    2.times do
      connection.exec_query('INSERT INTO adapter_generated (label) VALUES ($1)', 'generated_write', [generated_label], prepare: true)
    end
    begin
      connection.execute("INSERT INTO adapter_generated (label) VALUES ('staged'), (NULL)")
      raise 'failed generated row unexpectedly succeeded'
    rescue ActiveRecord::StatementInvalid => error
      expect(sqlstate(error), '23502', 'generated row constraint failure')
    end
    connection.execute("INSERT INTO adapter_generated (label) VALUES ('after failure')")
    generated = connection.exec_query('SELECT id, label FROM adapter_generated ORDER BY id')
    expect(generated.cast_values, [[10, 'generated'], [11, 'generated'], [14, 'after failure']], 'generated IDs preserve failed allocation gaps')
    report[:outcomes][:sequence_default_rows] = generated.cast_values
    connection.execute('DROP TABLE adapter_generated')
    connection.execute('DROP SEQUENCE adapter_generated_ids')
    report[:phase] = 'altered_defaults'
    connection.execute('CREATE SEQUENCE adapter_altered_ids START 30')
    connection.execute('CREATE TABLE adapter_altered (id bigint, label text)')
    connection.execute("ALTER TABLE ONLY public.adapter_altered ALTER COLUMN id SET DEFAULT nextval('adapter_altered_ids')")
    connection.execute("ALTER TABLE adapter_altered ALTER label SET DEFAULT 'installed'")
    connection.exec_query('INSERT INTO adapter_altered DEFAULT VALUES', 'altered_write', [], prepare: true)
    connection.execute('ALTER TABLE adapter_altered ALTER label DROP DEFAULT')
    connection.execute('INSERT INTO adapter_altered (id) VALUES (DEFAULT)')
    altered = connection.exec_query('SELECT id, label FROM adapter_altered ORDER BY id')
    expect(altered.cast_values, [[30, 'installed'], [31, nil]], 'post-creation defaults and removal')
    report[:outcomes][:altered_default_rows] = altered.cast_values
    connection.execute('ALTER TABLE adapter_altered ALTER id DROP DEFAULT')
    connection.execute('DROP SEQUENCE adapter_altered_ids')
    connection.execute('DROP TABLE adapter_altered')

    report[:phase] = 'sequence_ownership'
    connection.execute('CREATE TABLE adapter_owned (id bigint)')
    connection.execute('CREATE SEQUENCE adapter_owned_ids START 40')
    connection.execute('ALTER SEQUENCE adapter_owned_ids OWNED BY public.adapter_owned.id')
    connection.execute("ALTER TABLE adapter_owned ALTER id SET DEFAULT nextval('adapter_owned_ids')")
    connection.exec_query('INSERT INTO adapter_owned DEFAULT VALUES', 'owned_write', [], prepare: true)
    owned = connection.exec_query('SELECT id FROM adapter_owned')
    expect(owned.cast_values, [40], 'owned sequence generated value')
    connection.execute('DROP TABLE adapter_owned')
    begin
      connection.execute("SELECT nextval('adapter_owned_ids')")
      raise 'owned sequence survived its table'
    rescue ActiveRecord::StatementInvalid => error
      expect(sqlstate(error), '42P01', 'owner drop removes sequence')
    end
    connection.execute('CREATE SEQUENCE adapter_owned_ids START 70')
    connection.execute('CREATE TABLE adapter_owner_again (id bigint)')
    connection.execute('ALTER SEQUENCE adapter_owned_ids OWNED BY adapter_owner_again.id')
    connection.execute('ALTER SEQUENCE adapter_owned_ids OWNED BY NONE')
    connection.execute('DROP TABLE adapter_owner_again')
    detached = connection.exec_query("SELECT nextval('adapter_owned_ids')")
    expect(detached.cast_values, [70], 'detached sequence survives its former owner')
    report[:outcomes][:sequence_ownership] = [owned.cast_values, detached.cast_values]
    connection.execute('DROP SEQUENCE adapter_owned_ids')

    report[:phase] = 'named_not_null'
    connection.execute('CREATE TABLE adapter_named_required (id int CONSTRAINT "Required ID" NOT NULL DEFAULT 7, label text CONSTRAINT required_label NOT NULL)')
    label_bind = ActiveRecord::Relation::QueryAttribute.new('label', 'present', ActiveRecord::Type::String.new)
    connection.exec_query('INSERT INTO adapter_named_required (label) VALUES ($1)', 'named_required_write', [label_bind], prepare: true)
    begin
      connection.execute("INSERT INTO adapter_named_required VALUES (8, 'staged'), (9, NULL)")
      raise 'named NOT NULL accepted NULL'
    rescue ActiveRecord::StatementInvalid => error
      expect(sqlstate(error), '23502', 'named constraint rejects NULL')
    end
    required_rows = connection.exec_query('SELECT id, label FROM adapter_named_required ORDER BY id')
    expect(required_rows.cast_values, [[7, 'present']], 'named NOT NULL statement atomicity')
    report[:outcomes][:named_not_null] = required_rows.cast_values
    connection.execute('DROP TABLE adapter_named_required')

    report[:phase] = 'regclass'
    connection.execute('CREATE TABLE adapter_regclass_target (id bigint)')
    connection.execute('CREATE TABLE adapter_regclass_refs (id int, target regclass)')
    connection.execute("INSERT INTO adapter_regclass_refs VALUES (1,'public.adapter_regclass_target'::regclass)")
    resolved = connection.exec_query('SELECT target::text FROM adapter_regclass_refs')
    expect(resolved.cast_values, ['adapter_regclass_target'], 'stored regclass name resolution')
    original_oid = connection.exec_query('SELECT target::oid FROM adapter_regclass_refs').rows.first.first.to_s
    name_bind = ActiveRecord::Relation::QueryAttribute.new('name', 'public.adapter_regclass_target', ActiveRecord::Type::String.new)
    2.times do
      named = connection.exec_query('SELECT $1::text::regclass::text', 'regclass_name', [name_bind], prepare: true)
      expect(named.cast_values, ['adapter_regclass_target'], 'prepared runtime relation lookup')
    end
    connection.execute('DROP TABLE adapter_regclass_target')
    missing = connection.exec_query('SELECT target::text FROM adapter_regclass_refs')
    expect(missing.cast_values, [original_oid], 'dropped target retains numeric identity')
    connection.execute('CREATE TABLE adapter_regclass_target (id bigint)')
    stale = connection.exec_query('SELECT target::text FROM adapter_regclass_refs')
    expect(stale.cast_values, [original_oid], 'recreated name does not retarget stored regclass')
    connection.execute('CREATE SEQUENCE adapter_regclass_ids START 80')
    connection.execute("ALTER TABLE adapter_regclass_target ALTER id SET DEFAULT nextval('public.adapter_regclass_ids'::regclass)")
    connection.exec_query('INSERT INTO adapter_regclass_target DEFAULT VALUES', 'regclass_default', [], prepare: true)
    generated = connection.exec_query('SELECT id FROM adapter_regclass_target')
    expect(generated.cast_values, [80], 'explicit regclass sequence default')
    report[:outcomes][:regclass] = { resolved: resolved.cast_values, stale_identity_preserved: stale.cast_values == [original_oid], generated: generated.cast_values }
    connection.execute('DROP TABLE adapter_regclass_refs')
    connection.execute('DROP TABLE adapter_regclass_target')
    connection.execute('DROP SEQUENCE adapter_regclass_ids')

    report[:outcomes][:typed_rows] = read_rows(connection, "#{projection} ORDER BY id", initial)
    expect(report[:outcomes][:typed_rows][:columns], columns, 'typed column names')
    report[:outcomes][:prepared_reuse] = [1, 2, 1].map do |id|
      read_prepared.call(id, [initial[id - 1]])
    end
    report[:outcomes][:missing_prepared_row] = read_prepared.call(99, [])

    report[:phase] = 'transaction_commit'
    connection.transaction do
      connection.execute("INSERT INTO adapter_rows VALUES (4, 42, 'committed', true)")
      report[:outcomes][:commit_inside] = read_prepared.call(4, [[4, 42, 'committed', true]])
    end
    report[:outcomes][:after_commit] = read_ids.call([1, 2, 3, 4])

    report[:phase] = 'transaction_rollback'
    connection.transaction do
      connection.execute("INSERT INTO adapter_rows VALUES (5, 50, 'rolled back', false)")
      report[:outcomes][:rollback_inside] = read_prepared.call(5, [[5, 50, 'rolled back', false]])
      raise ActiveRecord::Rollback
    end
    report[:outcomes][:after_rollback] = read_ids.call([1, 2, 3, 4])

    # The invalid input comes from a stored row, so this is an execution error,
    # independent of either engine's constant-folding policy.
    invalid_read = 'SELECT label::int FROM adapter_rows WHERE id = 1'
    report[:phase] = 'rescued_error_inside_transaction'
    observed = []
    connection.transaction do
      connection.execute("INSERT INTO adapter_rows VALUES (6, 60, 'must roll back', true)")
      begin
        connection.exec_query(invalid_read, 'operations_invalid_read')
        raise 'invalid stored input unexpectedly succeeded'
      rescue ActiveRecord::StatementInvalid => error
        observed << sqlstate(error)
        expect(observed.last, '22P02', 'stored value conversion error')
      end
      begin
        connection.exec_query('SELECT id FROM adapter_rows', 'operations_failed_transaction')
        raise 'failed transaction unexpectedly accepted a read'
      rescue ActiveRecord::StatementInvalid => error
        observed << sqlstate(error)
        expect(observed.last, '25P02', 'failed transaction state')
      end
      raise ActiveRecord::Rollback
    end
    report[:outcomes][:rescued_error_codes] = observed
    report[:outcomes][:after_rescued_error] = read_ids.call([1, 2, 3, 4])

    report[:phase] = 'propagated_error_rollback'
    propagated = nil
    begin
      connection.transaction do
        connection.execute("INSERT INTO adapter_rows VALUES (7, 70, 'automatic rollback', true)")
        connection.exec_query(invalid_read, 'operations_propagated_error')
      end
      raise 'transaction error did not propagate'
    rescue ActiveRecord::StatementInvalid => error
      propagated = sqlstate(error)
      expect(propagated, '22P02', 'propagated conversion error')
    end
    report[:outcomes][:propagated_error_code] = propagated
    report[:outcomes][:after_propagated_error] = read_ids.call([1, 2, 3, 4])

    report[:phase] = 'recovered_transaction_and_prepared_reuse'
    connection.transaction do
      connection.execute("INSERT INTO adapter_rows VALUES (8, 80, 'after recovery', false)")
    end
    report[:outcomes][:recovered_prepared_reuse] = [
      read_prepared.call(4, [[4, 42, 'committed', true]]),
      read_prepared.call(8, [[8, 80, 'after recovery', false]]),
    ]
    report[:outcomes][:final_rows] = read_ids.call([1, 2, 3, 4, 8])
    prepared_events = report[:queries].select { |query| query[:sql] == prepared_sql }
    names = prepared_events.map { |query| query[:statement_name] }
    raise 'table reads did not reuse one named prepared statement' if names.empty? || names.any?(&:nil?) || names.uniq.length != 1
    report[:outcomes][:prepared_execution_count] = names.length
    expect(names.length, 8, 'prepared execution count')
    controls = report[:queries].filter_map do |query|
      query[:sql] if %w[BEGIN COMMIT ROLLBACK].include?(query[:sql])
    end
    expect(controls, %w[BEGIN COMMIT BEGIN ROLLBACK BEGIN ROLLBACK BEGIN ROLLBACK BEGIN COMMIT],
      'materialized adapter transaction commands')
    report[:outcomes][:transaction_commands] = controls
    expect(connection.open_transactions, 0, 'adapter transaction count after recovery')
    report[:outcomes][:open_transactions] = connection.open_transactions
    expect(connection.raw_connection.equal?(original_connection), true, 'same driver connection after recovery')
    expect(connection.raw_connection.backend_pid, original_backend_pid, 'same backend after recovery')
    report[:outcomes][:same_connection_after_recovery] = true
    report[:server_version] = connection.raw_connection.server_version
    connection.execute('DROP TABLE adapter_rows')
  end
  report[:status] = 'passed'
rescue StandardError => error
  report[:status] = 'blocked'
  report[:error] = {class: error.class.name, message: error.message,
                    cause: error.cause&.class&.name, sqlstate: sqlstate(error)}
ensure
  ActiveRecord::Base.connection_pool.disconnect! if ActiveRecord::Base.connection_pool
  ActiveSupport::Notifications.unsubscribe(subscriber)
end
puts JSON.pretty_generate(report)
