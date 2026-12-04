# Crates

Rust crates for Omdb live here.

## Directories

- `omdb-core/` - application orchestration: connections, queries, schema operations, data workflows, AI tools, administration, persistence, safety, and host services.
- `omdb-types/` - shared connection, query, metadata, and serialization contracts; generated database identities.
- `omdb-sql/` - SQL parsing, dialects, analysis, risk classification, DDL/DML generation, and schema diff planning.
- `omdb-drivers/` - native database adapters, database Agents, tunnels, execution budgets, and driver lifecycle.
- `omdb-formats/` - data formatting and file encoders, independent of database connections.
- `omdb-ai-provider/` - AI provider clients, CLI adapters, streaming, and token usage.
- `omdb-plugin-runtime/` - plugin packages, signatures, marketplace, subprocess sessions, and host requests.
- `omdb-platform/` - shared process, path, proxy, download, version, and host-prompt primitives.
- `omdb-web/` - the Docker/web backend service binary published as `omdb-web`.
- `omdb-cli/` - the command-line application.
- `omdb-mcp/` - the MCP service library and binary.
- `omdb-sqlite-worker/` - the isolated SQLite file-host worker and protocol.

The workspace root is defined in the repository-level `Cargo.toml`.

See [ARCHITECTURE.md](ARCHITECTURE.md) for dependency rules, compatibility exports, feature selection, and validation commands.
