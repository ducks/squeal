# Run from a disposable development checkout with an isolated Redis and Squeal.
port = Integer(ENV.fetch("UNICORN_PORT"))
db_port = Integer(ENV.fetch("PGPORT"))
if ENV.key?("SQUEAL_PROBE_NONCE") && Dir.glob("db/schema_cache.*").any?
  abort "remove the schema cache dump from the disposable checkout before testing live discovery"
end
require File.expand_path("config/environment", Dir.pwd)
require "puma"

initial_ids = ActiveRecord::Base.connection_pool.with_connection do |connection|
  db = connection.raw_connection
  abort "unexpected database endpoint" unless db.host == "127.0.0.1" && db.port == db_port
  if ENV.key?("SQUEAL_PROBE_NONCE")
    require_relative "discourse_reply"
    prepare_reply_member(connection)
  end
  connection.select_values("SELECT id FROM stylesheet_cache WHERE target = 'common'")
end

server = Puma::Server.new(Rails.application)
server.add_tcp_listener("127.0.0.1", port)
server.run
begin
  url = "http://localhost:#{server.connected_ports.first}"
  command = ["node", File.join(__dir__, "discourse_browser.cjs"), url]
  command << ENV.fetch("SQUEAL_SCREENSHOTS") if ENV.key?("SQUEAL_SCREENSHOTS")
  system(*command, exception: true)
  if ENV.key?("SQUEAL_PROBE_NONCE")
    # Post#index_search queues its work after commit.
    Scheduler::Defer.stop!(finish_work: true)
  end
  # The browser can outlive Squeal's 30-second idle socket deadline.
  connection = ActiveRecord::Base.connection
  connection.verify!
  sizes = connection.select_rows(
    "SELECT id, char_length(content), char_length(source_map) FROM stylesheet_cache WHERE target = 'common'"
  )
  inserted = sizes.find do |id, css, map|
    !initial_ids.include?(id) && css.to_i > 0 && map.to_i > 0
  end
  abort "expected a new common stylesheet and source map on a fresh fixture" unless inserted
  puts "New stylesheet #{inserted[0]} has #{inserted[1]} CSS and #{inserted[2]} source map characters"
ensure
  server.stop(true)
end
