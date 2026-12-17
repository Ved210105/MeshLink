//! Round-trip serialization of every message type through payload + frame + chunking.

mod common;

use meshlink_proto::chunk::split_message;
use meshlink_proto::limits::MAX_PAYLOAD;
use meshlink_proto::msg::{ClipMeta, ClipboardText};
use meshlink_proto::{BStr, ClipId, DeviceId, Flags, Frame, Message, Reassembler};

fn wire_roundtrip(msg: &Message, stream: u32) -> Message {
    let payload = msg.encode_payload().unwrap();
    let mut seq = 0;
    let frames = split_message(
        msg.msg_type(),
        msg.default_flags(),
        stream,
        &mut seq,
        &payload,
    )
    .unwrap();
    let mut r = Reassembler::default();
    let mut out = None;
    for f in frames {
        let decoded = Frame::decode(&f.encode()).unwrap();
        if let Some(a) = r.push(decoded).unwrap() {
            assert!(out.is_none(), "exactly one assembled unit");
            out = Some(a.decode().unwrap());
        }
    }
    out.unwrap()
}

#[test]
fn all_messages_roundtrip() {
    for (name, msg) in common::all() {
        assert_eq!(wire_roundtrip(&msg, 0), msg, "{name}");
        // Payload-level too.
        let p = msg.encode_payload().unwrap();
        assert_eq!(
            Message::decode_payload(msg.msg_type(), msg.default_flags(), &p).unwrap(),
            msg,
            "{name}"
        );
    }
}

#[test]
fn optional_flag_is_set_for_optional_types() {
    for (name, msg) in common::all() {
        let optional = msg.default_flags().contains(Flags::OPTIONAL);
        assert_eq!(
            optional,
            Message::is_optional_type(msg.msg_type()),
            "{name}"
        );
    }
}

#[test]
fn large_text_clip_spans_frames_and_roundtrips() {
    let text = "Ω meshlink ".repeat(400_000); // ~4.4 MB > MAX_TEXT_CLIP? keep under 4 MiB:
    let text = &text[..{
        let mut e = meshlink_proto::limits::MAX_TEXT_CLIP;
        while !text.is_char_boundary(e) {
            e -= 1;
        }
        e
    }];
    let msg = Message::ClipboardText(ClipboardText {
        meta: ClipMeta {
            clip_id: ClipId(1),
            origin: DeviceId([1; 16]),
            lamport: 1,
        },
        text: BStr::new(text).unwrap(),
    });
    let payload_len = msg.encode_payload().unwrap().len();
    assert!(payload_len > MAX_PAYLOAD * 60);
    assert_eq!(wire_roundtrip(&msg, 3), msg);
}

#[test]
fn oversize_text_rejected_at_decode() {
    // Hand-craft a CLIP_TEXT payload whose string is 1 byte over the limit.
    #[derive(serde::Serialize)]
    struct Raw<'a> {
        meta: ClipMeta,
        text: &'a str,
    }
    let big = "a".repeat(meshlink_proto::limits::MAX_TEXT_CLIP + 1);
    let p = postcard::to_allocvec(&Raw {
        meta: ClipMeta {
            clip_id: ClipId(1),
            origin: DeviceId([1; 16]),
            lamport: 1,
        },
        text: &big,
    })
    .unwrap();
    assert!(
        Message::decode_payload(meshlink_proto::msg::types::CLIP_TEXT, Flags::empty(), &p).is_err()
    );
}

#[test]
fn garbage_never_panics() {
    // Cheap deterministic "fuzz": every type code × pseudo-random payloads.
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    for ty in 0u8..=255 {
        for len in [0usize, 1, 2, 7, 33, 300] {
            let p: Vec<u8> = (0..len)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    x as u8
                })
                .collect();
            let _ = Message::decode_payload(ty, Flags::empty(), &p);
            let _ = Frame::decode(&p);
        }
    }
}
