# frozen_string_literal: true

# Load before Rails with bundle exec ruby -r ./observe.rb bin/pitchfork -x.
# RUBYOPT is too early to resolve pg before Bundler establishes its gem path.
# This is reference-only
# instrumentation: libpq records the traffic actually sent by the PG adapter.
require "pg"
require "json"
require "fileutils"
require "time"
require "weakref"

module SquealCapture
  raise "SQUEAL_CAPTURE=1 is required" unless ENV["SQUEAL_CAPTURE"] == "1"

  DIRECTORY = ENV.fetch("SQUEAL_CAPTURE_DIR")
  raise "SQUEAL_CAPTURE_DIR must be absolute" unless DIRECTORY.start_with?("/")
  FileUtils.mkdir_p(DIRECTORY, mode: 0o700)
  CONNECTIONS = []
  LOCK = Mutex.new

  def self.event(connection, event, details = {})
    path = connection.instance_variable_get(:@squeal_capture_metadata)
    return unless path

    record = {
      event: event,
      at: Time.now.utc.iso8601(6),
      pid: Process.pid,
      connection: connection.object_id,
    }.merge(details)
    File.open(path, "a", 0o600) { |file| file.puts(JSON.generate(record)) }
  end

  def self.attach(connection, stage)
    return connection if connection.instance_variable_defined?(:@squeal_capture_metadata)

    database = connection.db
    unless database&.start_with?("squeal_capture")
      raise "Refusing to trace a database outside the squeal_capture namespace"
    end

    base = File.join(DIRECTORY, "pg-#{Process.pid}-#{connection.object_id}")
    File.open("#{base}.jsonl", "wx", 0o600) {}
    connection.instance_variable_set(:@squeal_capture_metadata, "#{base}.jsonl")
    # pg duplicates the descriptor, retaining it until untrace/finish.
    File.open("#{base}.trace", "wx", 0o600) { |file| connection.trace(file) }
    LOCK.synchronize { CONNECTIONS << WeakRef.new(connection) }
    event(connection, "trace_attached", {
      stage: stage,
      database: database,
      trace_file: File.basename("#{base}.trace"),
      pg_gem_version: PG::VERSION,
      libpq_version: PG.library_version,
      startup_authentication_complete: false,
      scope: "libpq protocol trace from attachment; inferred parameter OIDs may be unspecified",
    })
    ready(connection) if connection.status == PG::CONNECTION_OK
    connection
  end

  def self.ready(connection)
    return if connection.instance_variable_get(:@squeal_capture_ready)

    connection.instance_variable_set(:@squeal_capture_ready, true)
    event(connection, "connection_ready", {
      backend_pid: connection.backend_pid,
      server_version: connection.server_version,
    })
  end

  def self.flush(connection, reason)
    return unless connection.instance_variable_defined?(:@squeal_capture_metadata)
    return if connection.finished?

    connection.untrace
    event(connection, "trace_flushed", reason: reason)
  end

  module Constructors
    def connect_start(...)
      SquealCapture.attach(super, "connect_start_before_poll")
    end

    def sync_connect(*args, **kwargs, &block)
      # The C implementation yields and closes when passed a block, so attach
      # inside that block, before the caller can configure the connection.
      if block
        super(*args, **kwargs) do |connection|
          block.call(SquealCapture.attach(connection, "sync_connect_after_connect"))
        end
      else
        SquealCapture.attach(super(*args, **kwargs), "sync_connect_after_connect")
      end
    end
  end

  module Lifecycle
    def connect_poll(...)
      result = super
      SquealCapture.ready(self) if result == PG::PGRES_POLLING_OK
      result
    end

    def finish(...)
      SquealCapture.flush(self, "finish")
      super
    end

    def close(...)
      SquealCapture.flush(self, "close")
      super
    end
  end
end

PG::Connection.singleton_class.prepend(SquealCapture::Constructors)
PG::Connection.prepend(SquealCapture::Lifecycle)

at_exit do
  SquealCapture::LOCK.synchronize do
    SquealCapture::CONNECTIONS.each do |reference|
      next unless reference.weakref_alive?

      SquealCapture.flush(reference.__getobj__, "process_exit")
    end
  end
end
