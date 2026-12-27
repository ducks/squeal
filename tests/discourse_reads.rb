require 'active_record'
require 'json'

ActiveRecord::Base.establish_connection(adapter: 'postgresql', host: '127.0.0.1',
  port: Integer(ARGV.fetch(0)), username: 'tester', database: 'postgres',
  connect_timeout: 3, sslmode: 'disable', gssencmode: 'disable')

ActiveRecord::Base.connection_pool.with_connection do |connection|
  tables = %w[site_settings schema_migrations themes flags]
  tables.each do |table|
    raise "missing #{table}" unless connection.table_exists?(table)
  end
  raise 'unexpected table' if connection.table_exists?('absent_relation')
  expected = JSON.parse(STDIN.read)
  columns = expected.to_h do |name, schema|
    actual = connection.columns(name)
    raise "unexpected columns in #{name}" unless actual.map(&:name) == schema.fetch('columns')
    keys = connection.primary_keys(name)
    raise "unexpected primary key in #{name} (#{keys.inspect})" unless keys == schema.fetch('primary')
    [name, actual.index_by(&:name)]
  end
  themes = columns.fetch('themes')
  actions = columns.fetch('post_action_types')
  raise 'unexpected themes schema' unless themes.size == 14 && themes.fetch('id').serial? &&
    themes.fetch('enabled').default == 'true' && themes.fetch('color_scheme_id').null
  raise 'unexpected post_action_types schema' unless actions.size == 9 &&
    actions.fetch('name_key').limit == 50 && !actions.fetch('name_key').null &&
    actions.fetch('is_flag').default == 'false' && actions.fetch('position').default == '0'
  migrations = connection.select_values('SELECT version FROM schema_migrations ORDER BY version')
  flags = connection.select_rows('SELECT id, name FROM flags ORDER BY id')
  raise 'unexpected migrations' unless migrations.length == 2608 && migrations.uniq.length == 2608
  raise 'unexpected flags' unless flags.length == 8 && flags.all? { |id, name| id.is_a?(Integer) && name.is_a?(String) }
  puts JSON.generate(active_record: ActiveRecord.version.to_s, tables: tables,
                     column_tables: columns.size, columns: columns.values.sum(&:size),
                     primary_keys: expected.count { |_, schema| !schema.fetch('primary').empty? },
                     migrations: migrations.length, flags: flags.length)
end
