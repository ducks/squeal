# Run from a disposable development checkout against the restored forum fixture.
port = Integer(ENV.fetch("PGPORT"))
require File.expand_path("config/environment", Dir.pwd)

ActiveRecord::Base.connection_pool.with_connection do |connection|
  db = connection.raw_connection
  abort "unexpected database endpoint" unless db.host == "127.0.0.1" && db.port == port
end

response = Rack::MockRequest.new(Rails.application).get(
  "/latest.json", "HTTP_HOST" => "localhost", "HTTP_ACCEPT" => "application/json"
)
abort "GET /latest.json returned #{response.status}" unless response.status == 200
topics = JSON.parse(response.body).fetch("topic_list").fetch("topics")
ids = topics.map { |topic| topic.fetch("id") }
abort "unexpected topic IDs #{ids.inspect}" unless ids == [5, 10, 8]
puts "GET /latest.json returned 200 with topics #{ids.inspect} on port #{port}"

expected_posts = { 5 => [6], 10 => [12, 13], 8 => [9, 10] }
ids.each do |id|
  path = "/t/#{id}.json"
  response = Rack::MockRequest.new(Rails.application).get(
    path, "HTTP_HOST" => "localhost", "HTTP_ACCEPT" => "application/json"
  )
  abort "GET #{path} returned #{response.status}" unless response.status == 200
  topic = JSON.parse(response.body)
  abort "unexpected topic for #{path}" unless topic.fetch("id") == id
  posts = topic.fetch("post_stream").fetch("posts")
  post_ids = posts.map do |post|
    abort "unexpected post topic for #{path}" unless post.fetch("topic_id") == id
    abort "empty post body for #{path}" if post.fetch("cooked").to_s.strip.empty?
    post.fetch("id")
  end
  abort "unexpected posts #{post_ids.inspect} for #{path}" unless post_ids == expected_posts.fetch(id)
  puts "GET #{path} returned 200 with posts #{post_ids.inspect}"
end
