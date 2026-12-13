use axum::{
    Json,
    body::Bytes,
    extract::{Extension, State},
    http::{StatusCode, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;

use super::{catalog, tools};
use crate::modules::tokens::TokenIdentity;

const JSONRPC_VERSION: &str = "2.0";
const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;

struct ParsedRequest {
    id: Option<Value>,
    method: String,
    params: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InitializeParams {
    #[serde(default)]
    protocol_version: Option<String>,
}

#[derive(Deserialize)]
struct ToolCallParams {
    name: String,
    #[serde(default)]
    arguments: Value,
}

#[derive(Serialize)]
struct EmptyObject {}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InitializeResult {
    protocol_version: &'static str,
    capabilities: ServerCapabilities,
    server_info: ServerInfo,
}

#[derive(Serialize)]
struct ServerCapabilities {
    tools: EmptyObject,
}

#[derive(Serialize)]
struct ServerInfo {
    name: &'static str,
    version: &'static str,
}

#[derive(Serialize)]
struct RpcOkResponse<T> {
    jsonrpc: &'static str,
    id: Value,
    result: T,
}

#[derive(Serialize)]
struct RpcErrorResponse {
    jsonrpc: &'static str,
    id: Value,
    error: RpcError,
}

#[derive(Serialize)]
struct RpcError {
    code: i32,
    message: &'static str,
}

impl RpcError {
    const fn new(code: i32, message: &'static str) -> Self {
        Self { code, message }
    }
}

/// Handles a single JSON-RPC 2.0 MCP request over Streamable HTTP.
pub(super) async fn handle_request(
    State(pool): State<PgPool>,
    Extension(identity): Extension<TokenIdentity>,
    body: Bytes,
) -> Response {
    let request = match parse_rpc_request(&body) {
        Ok(request) => request,
        Err(error) => return rpc_error_response(Value::Null, error),
    };

    // JSON-RPC notifications omit `id` and expect `202 Accepted` with no response body.
    let Some(id) = request.id else {
        return StatusCode::ACCEPTED.into_response();
    };

    match request.method.as_str() {
        "initialize" => rpc_ok_response(id, build_initialize_result(request.params)),
        "ping" => rpc_ok_response(id, EmptyObject {}),
        "tools/list" => rpc_ok_response(id, catalog::list_result()),
        "tools/call" => match handle_tool_call(&pool, identity, request.params).await {
            Ok(result) => rpc_ok_response(id, result),
            Err(error) => rpc_error_response(id, error),
        },
        _ => rpc_error_response(id, RpcError::new(METHOD_NOT_FOUND, "Method not found")),
    }
}

fn parse_rpc_request(body: &[u8]) -> Result<ParsedRequest, RpcError> {
    let raw: Value =
        serde_json::from_slice(body).map_err(|_| RpcError::new(PARSE_ERROR, "Parse error"))?;
    let mut object = match raw {
        Value::Object(map) => map,
        Value::Array(_) => {
            return Err(RpcError::new(
                INVALID_REQUEST,
                "Batch requests are not supported",
            ));
        }
        _ => return Err(RpcError::new(INVALID_REQUEST, "Invalid Request")),
    };

    if object.get("jsonrpc").and_then(Value::as_str) != Some(JSONRPC_VERSION) {
        return Err(RpcError::new(
            INVALID_REQUEST,
            "Unsupported JSON-RPC version",
        ));
    }
    let Some(Value::String(method)) = object.remove("method") else {
        return Err(RpcError::new(INVALID_REQUEST, "Invalid Request"));
    };
    let id = object.remove("id");
    if id.as_ref().is_some_and(|value| !is_valid_id(value)) {
        return Err(RpcError::new(INVALID_REQUEST, "Invalid request id"));
    }

    Ok(ParsedRequest {
        id,
        method,
        params: object.remove("params"),
    })
}

fn build_initialize_result(params: Option<Value>) -> InitializeResult {
    let requested = params
        .and_then(|value| serde_json::from_value::<InitializeParams>(value).ok())
        .and_then(|parsed| parsed.protocol_version);

    let protocol_version = requested
        .as_deref()
        .and_then(|version| {
            SUPPORTED_PROTOCOL_VERSIONS
                .iter()
                .copied()
                .find(|&supported| supported == version)
        })
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);

    InitializeResult {
        protocol_version,
        capabilities: ServerCapabilities {
            tools: EmptyObject {},
        },
        server_info: ServerInfo {
            name: "payra",
            version: env!("CARGO_PKG_VERSION"),
        },
    }
}

async fn handle_tool_call(
    pool: &PgPool,
    identity: TokenIdentity,
    params: Option<Value>,
) -> Result<tools::ToolCallResult, RpcError> {
    let params = params.ok_or(RpcError::new(INVALID_PARAMS, "Missing params"))?;
    let call: ToolCallParams = serde_json::from_value(params)
        .map_err(|_| RpcError::new(INVALID_PARAMS, "Invalid tools/call params"))?;

    tools::execute(pool, identity, &call.name, call.arguments)
        .await
        .map_err(|message| RpcError::new(INVALID_PARAMS, message))
}

fn is_valid_id(id: &Value) -> bool {
    id.is_string() || id.is_number() || id.is_null()
}

fn rpc_ok_response(id: Value, result: impl Serialize) -> Response {
    let payload = RpcOkResponse {
        jsonrpc: JSONRPC_VERSION,
        id,
        result,
    };
    (StatusCode::OK, [(CACHE_CONTROL, "no-store")], Json(payload)).into_response()
}

fn rpc_error_response(id: Value, error: RpcError) -> Response {
    let payload = RpcErrorResponse {
        jsonrpc: JSONRPC_VERSION,
        id,
        error,
    };
    (StatusCode::OK, [(CACHE_CONTROL, "no-store")], Json(payload)).into_response()
}
