use std::sync::LazyLock;

use serde::Serialize;
use serde_json::{Value, json};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolDefinition {
    name: &'static str,
    description: &'static str,
    input_schema: Value,
}

static TOOLS_LIST_RESULT: LazyLock<Value> = LazyLock::new(|| {
    json!({
        "tools": [
            get_credit_balance_tool(),
            get_analytics_tool(),
            list_contacts_tool(),
            save_contact_tool(),
            list_messages_tool(),
            schedule_sms_tool(),
            edit_sms_tool(),
            delete_sms_tool(),
        ]
    })
});

/// Returns the cached `tools/list` payload advertised to MCP clients.
pub(super) fn list_result() -> &'static Value {
    &TOOLS_LIST_RESULT
}

fn get_credit_balance_tool() -> ToolDefinition {
    tool(
        "get_credit_balance",
        "Get the authenticated Payra account's active SMS credit balance, reserved credits, and expiry timestamp.",
        empty_object_schema(),
    )
}

fn get_analytics_tool() -> ToolDefinition {
    tool(
        "get_analytics",
        "Get daily SMS activity (sent, issues) and upcoming queued counts for the account.",
        json!({
            "type": "object",
            "properties": {
                "period": {
                    "type": "string",
                    "enum": ["today", "week", "month"],
                    "description": "Time window to summarize (defaults to 'week')."
                }
            },
            "additionalProperties": false
        }),
    )
}

fn list_contacts_tool() -> ToolDefinition {
    tool(
        "list_contacts",
        "List all saved SMS contacts (id, phone, name) for the account. Use contact IDs from this list when calling schedule_sms.",
        empty_object_schema(),
    )
}

fn save_contact_tool() -> ToolDefinition {
    tool(
        "save_contact",
        "Save a Bangladesh mobile contact for the account (or return the existing contact if the phone number is already saved).",
        json!({
            "type": "object",
            "properties": {
                "phone": {
                    "type": "string",
                    "description": "Bangladesh mobile number (e.g. '01712345678' or '+8801712345678')."
                },
                "name": {
                    "type": "string",
                    "description": "Optional display name for the contact."
                }
            },
            "required": ["phone"],
            "additionalProperties": false
        }),
    )
}

fn list_messages_tool() -> ToolDefinition {
    tool(
        "list_messages",
        "List scheduled and sent SMS jobs for the account with optional pagination, search, status filter, operator prefix filter, and sorting.",
        json!({
            "type": "object",
            "properties": {
                "page": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "1-based page number (10 jobs per page)."
                },
                "q": {
                    "type": "string",
                    "description": "Search text matching message body, contact name, or phone number."
                },
                "status": {
                    "type": "string",
                    "enum": ["queued", "sending", "sent", "failed", "partial", "unknown", "expired"],
                    "description": "Optional status filter."
                },
                "prefix": {
                    "type": "string",
                    "enum": ["013", "014", "015", "016", "017", "018", "019"],
                    "description": "Optional Bangladesh operator prefix filter."
                },
                "sort": {
                    "type": "string",
                    "enum": ["newest", "recipient_asc", "recipient_desc", "scheduled_at_asc", "scheduled_at_desc"],
                    "description": "Sort order (defaults to 'newest')."
                }
            },
            "additionalProperties": false
        }),
    )
}

fn schedule_sms_tool() -> ToolDefinition {
    tool(
        "schedule_sms",
        "Schedule an SMS to one or more saved contacts at 1 to 5 future UTC timestamps. Requires saved contact IDs, a message of up to 5 SMS parts, send times at least 10 minutes in the future, and sufficient active credits.",
        json!({
            "type": "object",
            "properties": {
                "message": {
                    "type": "string",
                    "description": "SMS body text (non-empty, up to 5 SMS parts)."
                },
                "recipient_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "minItems": 1,
                    "description": "Saved contact UUIDs from list_contacts or save_contact."
                },
                "send_times": {
                    "type": "array",
                    "items": { "type": "string", "format": "date-time" },
                    "minItems": 1,
                    "maxItems": 5,
                    "description": "1 to 5 distinct ISO-8601 UTC timestamps at least 10 minutes from now."
                }
            },
            "required": ["message", "recipient_ids", "send_times"],
            "additionalProperties": false
        }),
    )
}

fn edit_sms_tool() -> ToolDefinition {
    tool(
        "edit_sms",
        "Edit the message text and/or scheduled UTC send time of an owned SMS job that is still queued.",
        json!({
            "type": "object",
            "properties": {
                "job_id": {
                    "type": "string",
                    "description": "UUID of the queued SMS job to edit."
                },
                "message": {
                    "type": "string",
                    "description": "Updated SMS body text (up to 5 SMS parts)."
                },
                "send_at": {
                    "type": "string",
                    "format": "date-time",
                    "description": "Updated ISO-8601 UTC send time (at least 10 minutes from now)."
                }
            },
            "required": ["job_id"],
            "additionalProperties": false
        }),
    )
}

fn delete_sms_tool() -> ToolDefinition {
    tool(
        "delete_sms",
        "Permanently delete an owned SMS job (refunding reserved credits if it is still queued; cannot delete a job currently being sent).",
        json!({
            "type": "object",
            "properties": {
                "job_id": {
                    "type": "string",
                    "description": "UUID of the SMS job to delete."
                }
            },
            "required": ["job_id"],
            "additionalProperties": false
        }),
    )
}

fn tool(name: &'static str, description: &'static str, input_schema: Value) -> ToolDefinition {
    ToolDefinition {
        name,
        description,
        input_schema,
    }
}

fn empty_object_schema() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false
    })
}
