use axum::{
    Router,
    routing::{get, post},
    extract::Json as JsonExt,
    response::Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;

use super::{api_ok, api_error};
use crate::state;

pub fn routes() -> Router {
    Router::new()
        .route("/cdu/configuration", get(get_configuration).post(set_configuration))
}

async fn get_configuration() -> Json<Value> {
    let params = state::PARAMS_CONFIG.read();
    if let Some(ref store) = *params {
        let config = store.config.read();
        return api_ok(config.clone());
    }
    api_ok(json!({}))
}

async fn set_configuration(JsonExt(body): JsonExt<HashMap<String, Value>>) -> Json<Value> {
    let params = state::PARAMS_CONFIG.read();
    if let Some(ref store) = *params {
        for (key, value) in body {
            if let Err(e) = store.set(&key, value) {
                return api_error(&e.to_string());
            }
        }
        return api_ok(Value::Null);
    }
    api_error("配置存储未初始化")
}
