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
  migrations = connection.select_values('SELECT version FROM schema_migrations ORDER BY version')
  flags = connection.select_rows('SELECT id, name FROM flags ORDER BY id')
  raise 'unexpected migrations' unless migrations.length == 2608 && migrations.uniq.length == 2608
  raise 'unexpected flags' unless flags.length == 8 && flags.all? { |id, name| id.is_a?(Integer) && name.is_a?(String) }
  puts JSON.generate(active_record: ActiveRecord.version.to_s, tables: tables,
                     migrations: migrations.length, flags: flags.length)
end
