use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct McpRequest {
    pub jsonrpc: String,
    pub id: Option<serde_json::Value>,
    pub method: String,
    #[serde(default)]
    pub params: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct McpResponse {
    pub jsonrpc: String,
    pub id: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<McpError>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct McpError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

impl McpResponse {
    pub fn success(id: Option<serde_json::Value>, result: serde_json::Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn error(id: Option<serde_json::Value>, code: i32, message: String) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(McpError {
                code,
                message,
                data: None,
            }),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

pub fn tools_list() -> McpResponse {
    let tools = vec![
        ToolDefinition {
            name: "qmd_search".to_string(),
            description: "Search documents using hybrid search (BM25 + Vector)".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Search query text"
                    },
                    "collection": {
                        "type": "string",
                        "description": "Collection name to search in"
                    },
                    "limit": {
                        "type": "number",
                        "description": "Maximum results to return",
                        "default": 10
                    }
                },
                "required": ["query"]
            }),
        },
        ToolDefinition {
            name: "qmd_get_file".to_string(),
            description: "Get full document content by document ID or path".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "docid": {
                        "type": "string",
                        "description": "Document ID or path to retrieve"
                    },
                    "full": {
                        "type": "boolean",
                        "description": "Return full content or preview",
                        "default": false
                    }
                },
                "required": ["docid"]
            }),
        },
        ToolDefinition {
            name: "qmd_collections".to_string(),
            description: "List all indexed collections".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {}
            }),
        },
    ];

    McpResponse::success(None, serde_json::json!({ "tools": tools }))
}

pub fn server_info() -> McpResponse {
    McpResponse::success(
        None,
        serde_json::json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {
                "tools": {}
            },
            "serverInfo": {
                "name": "qmd",
                "version": "0.4.0"
            }
        }),
    )
}
