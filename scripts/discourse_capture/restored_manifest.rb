# frozen_string_literal: true

require "pg"
require "json"

database, output = ARGV
raise "explicit isolated restore database required" unless database&.match?(/\Asqueal_capture_restore_[a-z0-9_]+\z/)
raise "output path required" unless output

PG.connect(dbname: database) do |connection|
  raise "PostgreSQL 18.7 required" unless connection.server_version == 180007
  connection.exec("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
  tables = connection.exec(<<~SQL).to_a
    SELECT n.nspname AS schema, c.relname AS name
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE c.relkind IN ('r', 'p') AND n.nspname NOT IN ('pg_catalog', 'information_schema')
      AND n.nspname NOT LIKE 'pg_toast%' AND n.nspname NOT LIKE 'pg_temp_%'
    ORDER BY n.nspname, c.relname
  SQL
  tables.each do |table|
    relation = [table.fetch("schema"), table.fetch("name")].map { |name| connection.quote_ident(name) }.join(".")
    table["rows"] = connection.exec("SELECT count(*) FROM #{relation}").getvalue(0, 0).to_i
  end
  columns = connection.exec(<<~SQL).to_a
    SELECT n.nspname AS schema, c.relname AS table_name, a.attname AS column_name,
           a.attnum AS ordinal, tn.nspname AS type_schema, t.typname AS type_name,
           format_type(a.atttypid, a.atttypmod) AS declared_type,
           a.attnotnull AS not_null, a.attidentity AS identity, a.attgenerated AS generated,
           pg_get_expr(d.adbin, d.adrelid) AS default_expression
    FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid
    JOIN pg_namespace n ON n.oid = c.relnamespace
    JOIN pg_type t ON t.oid = a.atttypid JOIN pg_namespace tn ON tn.oid = t.typnamespace
    LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
    WHERE a.attnum > 0 AND NOT a.attisdropped AND c.relkind IN ('r', 'p')
      AND n.nspname NOT IN ('pg_catalog', 'information_schema')
      AND n.nspname NOT LIKE 'pg_toast%' AND n.nspname NOT LIKE 'pg_temp_%'
    ORDER BY n.nspname, c.relname, a.attnum
  SQL
  extensions = connection.exec("SELECT extname, extversion FROM pg_extension ORDER BY extname").to_a
  connection.exec("COMMIT")
  manifest = {reference_only: true, database: database, server_version: connection.server_version,
              extensions: extensions, tables: tables, columns: columns,
              field_encoding: "pg result values are strings or null; row counts are integers"}
  File.open(output, "wx", 0o600) { |file| file.puts(JSON.pretty_generate(manifest)) }
end
