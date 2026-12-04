#![recursion_limit = "256"]

pub mod approval;
pub mod backend;
pub mod diagnostics;
pub mod http;
pub mod http_auth;
pub mod paths;
pub mod plugin_tools;
pub mod products;
pub mod runtime;
pub mod server;
pub mod session;
pub mod transaction;
pub mod transport;

pub use backend::{ConnectionSummary, OmdbBackend, LocalBackend, UnavailableBackend, WebBackend};
pub use omdb_core::mongo_shell as mongo;
pub use http::{serve_streamable_http_on_listener, serve_streamable_http_with_shutdown, streamable_http_router};
pub use http_auth::HttpAuth;
pub use runtime::{HttpRuntimeConfig, McpTransport, RuntimeConfig};
pub use server::{OmdbMcpServer, McpScope};
pub use session::McpSessionStore;
pub use transport::with_legacy_discovery_fallback;

/// Serves the MCP protocol over stdio on the calling thread's runtime. Used by
/// the desktop binary's `--mcp-stdio` mode so an MCP client can launch the
/// same executable as a local stdio server.
pub async fn serve_stdio(backend: std::sync::Arc<dyn OmdbBackend>) -> Result<(), String> {
    use rmcp::ServiceExt as _;
    let transport = with_legacy_discovery_fallback(rmcp::transport::stdio());
    let service = OmdbMcpServer::new(backend)
        .serve(transport)
        .await
        .map_err(|error| error.to_string())?;
    service.waiting().await.map_err(|error| error.to_string())?;
    Ok(())
}
