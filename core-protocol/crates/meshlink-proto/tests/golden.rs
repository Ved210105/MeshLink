//! Wire-format lock: byte-exact fixtures for every message type (AGENTS.md §3.5).
//!
//! Fixtures live in `core-protocol/tests/golden/<name>.bin` and contain one complete frame
//! (16-byte header + payload, stream 0, seq 0). Any diff here is a wire break and requires a
//! `PROTOCOL_VERSION` bump. To (re)generate after an *intentional* version bump:
//! `MESHLINK_BLESS=1 cargo test -p meshlink-proto --test golden`.

mod common;

use std::collections::HashSet;
use std::path::PathBuf;

use meshlink_proto::chunk::split_message;
use meshlink_proto::{Frame, Message};

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden")
}

fn encode_frame(msg: &Message) -> Vec<u8> {
    let payload = msg.encode_payload().unwrap();
    let mut seq = 0;
    let frames = split_message(msg.msg_type(), msg.default_flags(), 0, &mut seq, &payload).unwrap();
    assert_eq!(frames.len(), 1, "golden samples must fit one frame");
    frames[0].encode()
}

#[test]
fn every_message_type_has_a_sample() {
    let samples = common::all();
    let mut seen = HashSet::new();
    for (_, m) in &samples {
        assert!(
            seen.insert(m.msg_type()),
            "duplicate sample for type {:#04x}",
            m.msg_type()
        );
    }
    for ty in 0u8..=255 {
        if Message::is_known_type(ty) {
            assert!(seen.contains(&ty), "no golden sample for type {ty:#04x}");
        }
    }
}

#[test]
fn golden_vectors_match() {
    let dir = golden_dir();
    let bless = std::env::var_os("MESHLINK_BLESS").is_some();
    if bless {
        std::fs::create_dir_all(&dir).unwrap();
    }
    let mut failures = Vec::new();
    for (name, msg) in common::all() {
        let bytes = encode_frame(&msg);
        let path = dir.join(format!("{name}.bin"));
        if bless {
            std::fs::write(&path, &bytes).unwrap();
            continue;
        }
        match std::fs::read(&path) {
            Ok(expected) if expected == bytes => {
                // And the fixture decodes back to the exact same message.
                let f = Frame::decode(&expected).unwrap();
                let back =
                    Message::decode_payload(f.header.msg_type, f.header.flags, &f.payload).unwrap();
                assert_eq!(back, msg, "{name}: fixture decodes to a different message");
            }
            Ok(expected) => failures.push(format!(
                "{name}: wire bytes changed\n  fixture: {}\n  now:     {}",
                hex(&expected),
                hex(&bytes)
            )),
            Err(e) => failures.push(format!("{name}: missing fixture {} ({e})", path.display())),
        }
    }
    assert!(
        failures.is_empty(),
        "golden mismatches (wire break → bump PROTOCOL_VERSION):\n{}",
        failures.join("\n")
    );
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
