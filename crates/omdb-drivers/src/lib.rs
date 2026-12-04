#![recursion_limit = "256"]

pub use omdb_sql_data::query_result_sql;

pub use omdb_driver_support::{query_messages, runtime_config, ssh_config};
pub use omdb_platform::download::DownloadSource;
pub use omdb_platform::{path_utils, process};
pub use omdb_sql_core::{mysql_ddl_normalize, mysql_event_sql, sql, sql_error_position, sqlserver_temporal};
pub use omdb_sql_dialect::sql_dialect;
pub use omdb_types::{database_manifest, models, types};

pub use omdb_driver_agent::{
    agent_catalog, agent_connection, agent_manager, agent_offline_export, agent_recovery, agent_runtime, agent_service,
    backend_error, database_capabilities, oracle_oci,
};
pub mod db;
pub use omdb_driver_support::execution;
pub mod metadata;
pub use omdb_driver_mongodb::{mongo_oidc, mongo_shell};
pub mod salesforce_oauth;
