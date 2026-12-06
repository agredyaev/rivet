//! Pure MCP JSON-RPC decoding shared by the runtime and fuzz targets.

use rmcp::model::ClientJsonRpcMessage;
use serde_json::Value;

pub const MAX_SESSION_ID_BYTES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionId {
    bytes: [u8; MAX_SESSION_ID_BYTES],
    len: usize,
}

pub const EMPTY_SESSION_ID: SessionId = SessionId {
    bytes: [0; MAX_SESSION_ID_BYTES],
    len: 0,
};

pub fn session_id(value: Option<&Value>) -> SessionId {
    let mut id = EMPTY_SESSION_ID;
    if let Some(value) = value
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() && value.len() <= MAX_SESSION_ID_BYTES)
    {
        id.bytes[..value.len()].copy_from_slice(value.as_bytes());
        id.len = value.len();
    }
    id
}

pub fn session_id_str(id: &SessionId) -> Option<&str> {
    (id.len != 0).then(|| std::str::from_utf8(&id.bytes[..id.len]).expect("UTF-8 session ID"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboundKind {
    Request,
    Notification,
    Unsupported,
}

pub fn decode_client_message(input: &[u8]) -> Result<ClientJsonRpcMessage, serde_json::Error> {
    serde_json::from_slice(input)
}

pub fn inbound_kind(message: &ClientJsonRpcMessage) -> InboundKind {
    match message {
        ClientJsonRpcMessage::Request(_) => InboundKind::Request,
        ClientJsonRpcMessage::Notification(_) => InboundKind::Notification,
        _ => InboundKind::Unsupported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_id_is_bounded_and_preserves_opaque_utf8() {
        for value in [
            serde_json::Value::Null,
            serde_json::json!(42),
            serde_json::json!({}),
            serde_json::json!(""),
            serde_json::json!("x".repeat(MAX_SESSION_ID_BYTES + 1)),
        ] {
            assert_eq!(session_id(Some(&value)), EMPTY_SESSION_ID);
        }
        assert_eq!(session_id(None), EMPTY_SESSION_ID);
        let value = serde_json::json!("é".repeat(MAX_SESSION_ID_BYTES / 2));
        let id = session_id(Some(&value));
        assert_eq!(session_id_str(&id), value.as_str());
        assert_eq!(session_id_str(&EMPTY_SESSION_ID), None);
    }

    #[test]
    fn classifies_request_notification_and_response() {
        let request =
            decode_client_message(br#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#)
                .unwrap();
        assert_eq!(inbound_kind(&request), InboundKind::Request);

        let notification =
            decode_client_message(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .unwrap();
        assert_eq!(inbound_kind(&notification), InboundKind::Notification);

        let response = decode_client_message(br#"{"jsonrpc":"2.0","id":1,"result":{}}"#).unwrap();
        assert_eq!(inbound_kind(&response), InboundKind::Unsupported);
    }
}
