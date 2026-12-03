# frozen_string_literal: true

require "json"
require "fileutils"
require "securerandom"

# Run through Rails runner only in a newly migrated, isolated dv database.
raise "SQUEAL_CAPTURE=1 is required" unless ENV["SQUEAL_CAPTURE"] == "1"
raise "Capture requires Rails development" unless Rails.env.development?

connection = ActiveRecord::Base.connection
database = connection.select_value("SELECT current_database()")
raise "Refusing to seed #{database.inspect}" unless database == "squeal_capture_development"
version = connection.select_value("SHOW server_version_num").to_i
raise "Reference must be PostgreSQL 18.7, got #{version}" unless version == 180007
raise "Capture requires a fresh database without human users" if User.where("id > 0").exists?
raise "Capture database is already read-only" if Discourse.readonly_mode?

settings = {
  login_required: false,
  must_approve_users: false,
  allow_new_registrations: false,
  disable_emails: "yes",
  enable_smtp: false,
  rate_limit_create_topic: 0,
  rate_limit_create_post: 0,
}
settings.each { |name, value| SiteSetting.public_send("#{name}=", value) }
# The caller must also stop the worker service: this lease ends after runner exits.
Sidekiq.pause!("squeal_capture")

admin = User.create!(
  username: "squeal_admin",
  name: "Synthetic Capture Admin",
  email: "squeal-admin@example.invalid",
  password: SecureRandom.hex(32),
  active: true,
  approved: true,
  admin: true,
  trust_level: 4,
)
member = User.create!(
  username: "squeal_member",
  name: "Synthetic Capture Member",
  email: "squeal-member@example.invalid",
  password: SecureRandom.hex(32),
  active: true,
  approved: true,
  trust_level: 3,
)
[admin, member].each do |user|
  Group.refresh_automatic_groups_for_user!(user)
  user.user_option.update!(timezone: "Etc/UTC")
end
group = Group.create!(name: "squeal_members")
group.add(member)

definitions = [
  {key: "alpha", name: "Capture Workshop", title: "Planning a synthetic workshop together", visibility: "public"},
  {key: "beta", name: "Capture Garden", title: "Growing a small synthetic community garden", visibility: "public"},
  {key: "private", name: "SQCAP Private Control", title: "SQCAP private discussion control topic", visibility: "restricted"},
]
categories = []
topics = []
posts = []
requests = []
private_sentinels = []
anonymous = Guardian.new

definitions.each_with_index do |definition, index|
  restricted = definition.fetch(:visibility) == "restricted"
  category = Category.create!(
    name: definition.fetch(:name),
    slug: "squeal-capture-#{definition.fetch(:key)}",
    color: restricted ? "808080" : "0088CC",
    text_color: "FFFFFF",
    user: admin,
    permissions: restricted ? {group.name => :full} : {everyone: :full},
  )
  marker = "SQCAP_#{definition.fetch(:key).upcase}_BODY_20261202"
  reply_marker = "SQCAP_#{definition.fetch(:key).upcase}_REPLY_20261202"
  first = PostCreator.create!(
    admin,
    title: definition.fetch(:title),
    raw: "#{marker}. This is synthetic forum content for the isolated database capture. Discussion number #{index + 1} contains no real user data.",
    category: category.id,
  )
  reply = PostCreator.create!(
    member,
    topic_id: first.topic_id,
    raw: "#{reply_marker}. A synthetic member contributes this reply to exercise the normal topic post stream and author relationships.",
  )
  topic = first.topic.reload
  category.reload
  [category, topic, first, reply].each do |record|
    visible = case record
    when Category then anonymous.can_see_category?(record)
    when Topic then anonymous.can_see_topic?(record)
    when Post then anonymous.can_see_post?(record)
    end
    raise "Unexpected anonymous visibility: #{record.class} #{record.id}" unless !!visible == !restricted
  end

  common = {key: definition.fetch(:key), visibility: definition.fetch(:visibility)}
  categories << common.merge(id: category.id, name: category.name, slug: category.slug, path: category.relative_url)
  topics << common.merge(id: topic.id, category_id: category.id, title: topic.title, path: topic.relative_url)
  [first, reply].zip([marker, reply_marker]).each do |post, sentinel|
    posts << common.merge(id: post.id, topic_id: topic.id, user_id: post.user_id, post_number: post.post_number, path: post.relative_url, sentinel: sentinel)
  end

  routes = [
    ["category", category.relative_url, "html", []],
    ["category_json", "#{category.relative_url}.json", "json", [topic.title]],
    ["topic", topic.relative_url, "html", []],
    ["topic_json", "#{topic.relative_url}.json", "json", [marker, reply_marker]],
    ["reply", reply.relative_url, "html", []],
    ["post_json", "/posts/#{first.id}.json", "json", [marker]],
    ["reply_json", "/posts/#{reply.id}.json", "json", [reply_marker]],
  ]
  routes.each do |name, path, format, tokens|
    requests << {
      name: "#{definition.fetch(:key)}_#{name}",
      path: path,
      visibility: definition.fetch(:visibility),
      format: format,
      required_tokens: restricted ? [] : tokens,
    }
  end
  private_sentinels.concat([category.name, topic.title, marker, reply_marker]) if restricted
end

requests.unshift(
  {name: "categories", path: "/categories", visibility: "public", format: "html", required_tokens: []},
  {name: "categories_json", path: "/categories.json", visibility: "public", format: "json", required_tokens: categories.select { |c| c[:visibility] == "public" }.map { |c| c[:name] }},
  {name: "latest", path: "/latest", visibility: "public", format: "html", required_tokens: []},
  {name: "latest_json", path: "/latest.json", visibility: "public", format: "json", required_tokens: topics.select { |t| t[:visibility] == "public" }.map { |t| t[:title] }},
)

# User read-only mode is persistent; internal application writes remain possible.
Discourse.enable_readonly_mode(Discourse::USER_READONLY_MODE_KEY)
readonly_ttl = Discourse.redis.ttl(Discourse::USER_READONLY_MODE_KEY)
raise "User read-only mode did not persist" unless Discourse.readonly_mode? && readonly_ttl == -1

table_counts = connection.tables.sort.to_h do |table|
  [table, connection.select_value("SELECT count(*) FROM #{connection.quote_table_name(table)}").to_i]
end
manifest = {
  schema_version: 1,
  synthetic: true,
  database: database,
  postgres_version_num: version,
  rails_environment: Rails.env.to_s,
  settings: settings,
  background_jobs: {paused_during_seed: Sidekiq.paused?, worker_service_must_remain_stopped: true},
  read_only: {key: Discourse::USER_READONLY_MODE_KEY, ttl: readonly_ttl},
  fixture: {
    users: [admin, member].map { |u| {id: u.id, username: u.username, email: u.email, admin: u.admin?} },
    restricted_group: {id: group.id, name: group.name},
    categories: categories,
    topics: topics,
    posts: posts,
  },
  requests: requests,
  private_sentinels: private_sentinels,
  table_counts: table_counts,
}
path = ENV.fetch("SQUEAL_CAPTURE_MANIFEST", Rails.root.join("tmp/squeal_capture/fixture.json").to_s)
FileUtils.mkdir_p(File.dirname(path))
File.write(path, JSON.pretty_generate(manifest) + "\n")
puts JSON.pretty_generate(manifest)
