use std::any::TypeId;

fn assert_same_type<Legacy: 'static, Extracted: 'static>() {
    assert_eq!(TypeId::of::<Legacy>(), TypeId::of::<Extracted>());
}

#[test]
fn extracted_crates_preserve_legacy_type_identity() {
    assert_same_type::<omdb_core::models::connection::ConnectionConfig, omdb_types::models::connection::ConnectionConfig>(
    );
    assert_same_type::<omdb_core::models::connection::DatabaseType, omdb_types::models::connection::DatabaseType>();
    assert_same_type::<omdb_core::types::QueryResult, omdb_types::types::QueryResult>();
    assert_same_type::<omdb_core::db::mysql::MySqlPool, omdb_drivers::db::mysql::MySqlPool>();
    assert_same_type::<omdb_core::db::agent_driver::AgentDriverClient, omdb_drivers::db::agent_driver::AgentDriverClient>(
    );
    assert_same_type::<omdb_core::schema_diff::SchemaDiffPreparation, omdb_sql::schema_diff::SchemaDiffPreparation>();
    assert_same_type::<
        omdb_core::table_structure_sql::TableStructureSqlOptions,
        omdb_sql::table_structure_sql::TableStructureSqlOptions,
    >();
    assert_same_type::<omdb_core::csv_export::CsvQuoteMode, omdb_formats::csv_export::CsvQuoteMode>();
    assert_same_type::<omdb_core::plugins::PluginManifest, omdb_plugin_runtime::plugins::PluginManifest>();
    assert_same_type::<omdb_core::ai::AiProvider, omdb_ai_provider::ai::AiProvider>();
    assert_same_type::<omdb_core::db::ssh_prompt::SshPromptRequest, omdb_platform::ssh_prompt::SshPromptRequest>();
    assert_same_type::<omdb_core::db::ssh_prompt::UserInputRequest, omdb_platform::ssh_prompt::UserInputRequest>();
}

#[test]
fn business_directories_preserve_legacy_namespaces() {
    assert_same_type::<omdb_core::storage::Storage, omdb_core::persistence::storage::Storage>();
    assert_same_type::<omdb_core::query_cancel::RunningTaskMetadata, omdb_core::query::query_cancel::RunningTaskMetadata>(
    );
}
