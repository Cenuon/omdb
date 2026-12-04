#![recursion_limit = "256"]

pub use omdb_driver_support::db::{safe_i64_to_json, with_connection_timeout, JS_MAX_SAFE_INTEGER};
pub use omdb_driver_support::document_result;
pub use omdb_types::{models, types};

pub mod mongo_driver;
pub mod mongo_oidc;
pub mod mongo_shell;
