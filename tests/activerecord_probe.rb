require 'json'
require 'active_record'
require 'pg'

report = {ruby: RUBY_VERSION, active_record: ActiveRecord.version.to_s,
          pg: PG::VERSION, libpq: PG.library_version, queries: [], phase: 'establish_connection'}
subscriber = ActiveSupport::Notifications.subscribe('sql.active_record') do |*args|
  payload = args.last
  report[:queries] << {sql: payload[:sql], name: payload[:name],
                       exception: payload[:exception], statement_name: payload[:statement_name]}
end
begin
  ActiveRecord::Base.establish_connection(adapter: 'postgresql', host: '127.0.0.1',
    port: Integer(ARGV.fetch(0)), username: 'tester', database: 'postgres',
    connect_timeout: 3, sslmode: 'disable', gssencmode: 'disable')
  report[:phase] = 'checkout_and_select'
  ActiveRecord::Base.connection_pool.with_connection do |connection|
    report[:select_one] = connection.select_value('SELECT 1')
    raise 'SELECT 1 mismatch' unless report[:select_one] == 1
    report[:phase] = 'prepared_reuse'
    report[:prepared_results] = [7, 9].map do |value|
      bind = ActiveRecord::Relation::QueryAttribute.new('n', value, ActiveRecord::Type::Integer.new)
      connection.exec_query('SELECT $1::int AS n', 'prepared_probe', [bind], prepare: true).rows
    end
    raise 'prepared result mismatch' unless report[:prepared_results] == [[[7]], [[9]]]
    report[:server_version] = connection.raw_connection.server_version
  end
  report[:status] = 'passed'
rescue StandardError => error
  cause = error.cause
  result = error.respond_to?(:result) ? error.result : (cause.respond_to?(:result) ? cause.result : nil)
  report[:status] = 'blocked'
  report[:error] = {class: error.class.name, message: error.message,
                    cause: cause&.class&.name, sqlstate: result&.error_field(PG::Result::PG_DIAG_SQLSTATE)}
ensure
  ActiveRecord::Base.connection_pool.disconnect! if ActiveRecord::Base.connection_pool
  ActiveSupport::Notifications.unsubscribe(subscriber)
end
puts JSON.pretty_generate(report)
