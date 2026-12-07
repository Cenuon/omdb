# Omdb CLI Command Reference

Use `omdb --help` as the authoritative reference for the installed CLI version.

## Environment and Connections

```bash
omdb doctor --json
omdb capabilities --json
omdb connections list --json
```

`doctor` reports connection storage and Desktop bridge health. `capabilities` identifies direct-query and bridge-required database types. Connection listings omit secrets.

## Schema Inspection

```bash
omdb schema list <connection> --json
omdb schema list <connection> --schema <schema> --database <database> --json
omdb schema describe <connection> <table> --json
omdb schema describe <connection> <table> --schema <schema> --database <database> --json
```

## Queries

```bash
omdb query <connection> "SELECT ..." --limit 50 --timeout 10s --json
omdb query <connection> --file ./query.sql --limit 50 --timeout 10s --json
```

Set `Omdb_CONNECTION` to omit the connection argument from `query` and `context` commands. If SQL begins with a dash, place `--` before the SQL argument.

Writes require `--allow-writes`. Dangerous SQL such as `DROP`, `TRUNCATE`, and `ALTER` requires both `--allow-writes` and `--allow-dangerous-sql`.

## Prompt Context

```bash
omdb context <connection>
omdb context <connection> --tables users,orders --max-tables 20
```

Prefer a table filter when the task concerns a known subset of the schema.

## DBML and Documentation

```bash
omdb dbml <connection> --out schema.dbml
omdb dbml <connection> --out schema.dbml --notes omdb-docs.json --tables users,orders
omdb docs <connection> --out schema.html --lang en
omdb docs <connection> --out schema.html --notes omdb-docs.json --lang zh-CN
```

Both commands accept `--schema`, `--database`, and `--tables`. An explicitly supplied `--notes` file must exist.

## Desktop Navigation

```bash
omdb open <connection> <table>
omdb open <connection> <table> --schema <schema> --database <database> --json
```

This command requires a running Omdb Desktop instance.

## Agent Skill Management

```bash
omdb agent setup
omdb agent status
omdb agent setup --force
omdb agent setup --skills-dir /custom/skills/root
```

The CLI contains the official Omdb Skill. `setup` installs or updates its Omdb-managed files under `~/.agents/skills/omdb` by default. It refuses to replace unmanaged or locally modified files unless `--force` is supplied. `status` does not modify files.
