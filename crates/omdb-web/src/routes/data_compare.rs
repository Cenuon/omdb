use axum::extract::State;
use axum::Json;
use std::sync::Arc;

use crate::error::AppError;
use crate::state::WebState;

pub async fn prepare_data_compare(
    Json(options): Json<omdb_core::data_compare::DataComparePreparationOptions>,
) -> Result<Json<omdb_core::data_compare::DataComparePreparation>, AppError> {
    omdb_core::data_compare::prepare_data_compare(options).map(Json).map_err(AppError::from)
}

pub async fn prepare_data_compare_from_tables(
    State(state): State<Arc<WebState>>,
    Json(options): Json<omdb_core::data_compare::DataCompareFromTablesOptions>,
) -> Result<Json<omdb_core::data_compare::DataCompareFromTablesPreparation>, AppError> {
    omdb_core::data_compare::prepare_data_compare_from_tables(&state.app, options)
        .await
        .map(Json)
        .map_err(AppError::from)
}

pub async fn prepare_data_compare_missing_target(
    State(state): State<Arc<WebState>>,
    Json(options): Json<omdb_core::data_compare::DataCompareMissingTargetOptions>,
) -> Result<Json<omdb_core::data_compare::DataCompareFromTablesPreparation>, AppError> {
    omdb_core::data_compare::prepare_data_compare_missing_target(&state.app, options)
        .await
        .map(Json)
        .map_err(AppError::from)
}

pub async fn build_data_compare_sync_plan(
    Json(options): Json<omdb_core::data_compare::DataCompareSyncPlanOptions>,
) -> Json<omdb_core::data_compare::DataCompareSyncPlan> {
    Json(omdb_core::data_compare::build_data_compare_sync_plan(options))
}
