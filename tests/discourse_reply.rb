# Use only on the copied synthetic fixture started by discourse_reply.py.
def prepare_reply_member(connection)
  abort "expected a disposable fixture" unless Rails.env.development? &&
    connection.select_value("SELECT username FROM users WHERE id=2") == "squeal_member" &&
    connection.select_value("SELECT nonce FROM squeal_probe") == ENV.fetch("SQUEAL_PROBE_NONCE")
  abort "expected tagging enabled" unless SiteSetting.tagging_enabled

  indexes = connection.indexes("user_emails").index_by(&:name)
  email = indexes.fetch("index_user_emails_on_email")
  primary = indexes.fetch("index_user_emails_on_user_id_and_primary")
  abort "unexpected user email indexes" unless indexes.size == 4 &&
    email.unique && email.columns == "lower((email)::text)" &&
    primary.unique && primary.columns == %w[user_id primary] && primary.where == '"primary"'
  puts "ActiveRecord discovered #{indexes.size} user email indexes from Squeal"

  report = TopicTrackingState.report(User.find(2))
  garden = report.find { |item| item.topic_id == 10 }
  tags = garden&.tags
  tags = JSON.parse(tags) if tags.is_a?(String)
  abort "expected the unread garden topic with basil tag" unless tags == [{ "id" => 1 }]
  puts "Verified signed-in tracking for the tagged unread topic"

  password = SecureRandom.hex(20)
  salt = SecureRandom.hex(16)
  algorithm = UserPassword::TARGET_PASSWORD_ALGORITHM
  digest = PasswordHasher.hash_password(password: password, salt: salt, algorithm: algorithm)
  changed = connection.update(<<~SQL)
    UPDATE user_passwords SET password_salt=#{connection.quote(salt)},
      password_algorithm=#{connection.quote(algorithm)}, password_hash=#{connection.quote(digest)},
      password_expired_at=NULL WHERE user_id=2
  SQL
  abort "missing password row" unless changed == 1
  connection.update(<<~SQL)
    UPDATE email_tokens SET confirmed=TRUE
    WHERE user_id=2 AND email='squeal-member@example.invalid'
  SQL
  ENV["SQUEAL_MEMBER_PASSWORD"] = password
end
