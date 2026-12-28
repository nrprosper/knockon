use serde_json::{Value, json};

/// Every request says its version, and there is no handshake.
pub const MODERN: &str = "2026-07-28";
/// Versions that start with `initialize`, the newest first.
const WITH_HANDSHAKE: [&str; 2] = ["2025-11-25", "2025-06-18"];
const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER: &str = "io.modelcontextprotocol/serverInfo";
/// The tools only change with the program, which also ends this server.
const FRESH_FOR_MS: u64 = 3_600_000;

const INSTRUCTIONS: &str = "\
knockon knows this TypeScript project the way its compiler does. Prefer it over text search for \
symbols: usages follow aliases, barrels and types, and hold no false matches. After you edit code, \
call check_impact to see new type errors, broken NestJS wiring, and the tests and routes that the \
edits reach. Before you rename or move something, preview it to see every place that changes. \
Answers always include the latest edits. Nothing here writes files.";

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const UNKNOWN_METHOD: i64 = -32601;
pub const INVALID_PARAMETERS: i64 = -32602;
const UNSUPPORTED_VERSION: i64 = -32022;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Era {
    Modern,
    WithHandshake,
}

#[derive(Debug, PartialEq)]
pub struct Refusal {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl Refusal {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
}

/// Which rules a request follows. A request without a version needs a handshake before it.
pub fn era(parameters: &Value, had_handshake: bool) -> Result<Era, Refusal> {
    let meta = &parameters["_meta"];
    match meta[VERSION].as_str() {
        Some(MODERN) if meta[CAPABILITIES].is_object() => Ok(Era::Modern),
        Some(MODERN) => {
            let reason = format!("_meta needs {CAPABILITIES}");
            Err(Refusal::new(INVALID_PARAMETERS, reason))
        }
        Some(requested) => Err(Refusal {
            code: UNSUPPORTED_VERSION,
            message: "Unsupported protocol version".to_owned(),
            data: Some(json!({ "supported": [MODERN], "requested": requested })),
        }),
        None if had_handshake => Ok(Era::WithHandshake),
        None => {
            let reason = format!("_meta needs {VERSION}, or send initialize first");
            Err(Refusal::new(INVALID_PARAMETERS, reason))
        }
    }
}

pub fn handshake(parameters: &Value) -> Value {
    let requested = parameters["protocolVersion"].as_str().unwrap_or_default();
    let known = WITH_HANDSHAKE.iter().find(|known| **known == requested);
    json!({
        "protocolVersion": known.unwrap_or(&WITH_HANDSHAKE[0]),
        "capabilities": { "tools": {} },
        "serverInfo": server(),
        "instructions": INSTRUCTIONS,
    })
}

pub fn discovery() -> Value {
    json!({
        "supportedVersions": [MODERN],
        "capabilities": { "tools": {} },
        "instructions": INSTRUCTIONS,
        "ttlMs": FRESH_FOR_MS,
        "cacheScope": "public",
    })
}

pub fn tool_list(tools: Value, era: Era) -> Value {
    match era {
        Era::Modern => json!({
            "tools": tools,
            "ttlMs": FRESH_FOR_MS,
            "cacheScope": "public",
        }),
        Era::WithHandshake => json!({ "tools": tools }),
    }
}

/// An error in here is meant for the agent, who can ask again in another way.
pub fn tool_result(text: &str, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

pub fn result(id: &Value, mut result: Value, era: Era) -> Value {
    if era == Era::Modern {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({ SERVER: server() });
    }
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn refusal(id: Option<&Value>, refusal: Refusal) -> Value {
    let mut error = json!({ "code": refusal.code, "message": refusal.message });
    if let Some(data) = refusal.data {
        error["data"] = data;
    }
    let mut message = json!({ "jsonrpc": "2.0", "error": error });
    if let Some(id) = id {
        message["id"] = id.clone();
    }
    message
}

pub fn progress(token: &Value, done: u32, total: u32) -> Value {
    let mut parameters = json!({
        "progressToken": token,
        "progress": done,
        "message": "Reading the project",
    });
    if total > 0 {
        parameters["total"] = json!(total);
    }
    json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": parameters })
}

fn server() -> Value {
    json!({ "name": "knockon", "title": "knockon", "version": env!("CARGO_PKG_VERSION") })
}
