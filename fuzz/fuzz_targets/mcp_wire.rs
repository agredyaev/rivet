#![no_main]

use libfuzzer_sys::fuzz_target;
use rivet::mcp_wire::{decode_client_message, inbound_kind, session_id, session_id_str};

fuzz_target!(|data: &[u8]| {
    let Ok(message) = decode_client_message(data) else {
        return;
    };

    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(data) {
        let meta = value.pointer("/params/_meta/openai~1session");
        let id = session_id(meta);
        assert_eq!(
            session_id_str(&id),
            meta.and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty()
                    && value.len() <= rivet::mcp_wire::MAX_SESSION_ID_BYTES)
        );
    }

    let kind = inbound_kind(&message);
    let encoded = serde_json::to_vec(&message).unwrap();
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(data)
        && value["method"] == "tools/call"
    {
        let expected = session_id(value.pointer("/params/_meta/openai~1session"));
        let encoded_value: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
        let actual = session_id(encoded_value.pointer("/params/_meta/openai~1session"));
        assert_eq!(actual, expected);
    }
    let reparsed = decode_client_message(&encoded).unwrap();
    assert_eq!(inbound_kind(&reparsed), kind);

    let encoded_again = serde_json::to_vec(&reparsed).unwrap();
    let reparsed_again = decode_client_message(&encoded_again).unwrap();
    assert_eq!(inbound_kind(&reparsed_again), kind);
});
