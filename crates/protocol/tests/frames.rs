use knockon_protocol::{
    ClientMessage, FrameDecoder, FrameError, Location, MAX_FRAME_BYTES, PROTOCOL_VERSION,
    ProtocolVersion, Query, Response, ServerMessage, UsagesPage, encode,
};

fn usages() -> ServerMessage {
    let location = Location {
        file: "src/é.ts".into(),
        line: 3,
        column: 7,
    };
    let page = UsagesPage {
        locations: vec![location],
        total: 1,
        last: true,
    };
    ServerMessage::Response {
        id: 9,
        response: Response::Usages(page),
    }
}

#[test]
fn decodes_a_message_that_arrives_one_byte_at_a_time() {
    let frame = encode(&usages()).unwrap();
    let mut decoder = FrameDecoder::default();
    let (last, start) = frame.split_last().unwrap();

    for byte in start {
        decoder.push(&[*byte]);
        assert!(decoder.decode::<ServerMessage>().unwrap().is_none());
    }
    decoder.push(&[*last]);

    assert_eq!(decoder.decode::<ServerMessage>().unwrap(), Some(usages()));
}

#[test]
fn decodes_several_messages_from_one_read() {
    let first = ClientMessage::Request {
        id: 1,
        query: Query::Status,
    };
    let second = ClientMessage::Cancel { id: 1 };
    let mut decoder = FrameDecoder::default();
    decoder.push(&[encode(&first).unwrap(), encode(&second).unwrap()].concat());

    assert_eq!(decoder.decode().unwrap(), Some(first));
    assert_eq!(decoder.decode().unwrap(), Some(second));
    assert_eq!(decoder.decode::<ClientMessage>().unwrap(), None);
}

#[test]
fn rejects_an_oversized_message_before_reading_it() {
    let mut decoder = FrameDecoder::default();
    decoder.push(&u32::try_from(MAX_FRAME_BYTES + 1).unwrap().to_be_bytes());

    assert!(matches!(
        decoder.decode::<ClientMessage>(),
        Err(FrameError::TooLarge(_))
    ));
}

#[test]
fn keeps_going_after_an_invalid_message() {
    let mut decoder = FrameDecoder::default();
    decoder.push(&[0, 0, 0, 2, b'{', b'}']);
    decoder.push(&encode(&ClientMessage::Shutdown).unwrap());

    assert!(matches!(
        decoder.decode::<ClientMessage>(),
        Err(FrameError::Json(_))
    ));
    assert_eq!(decoder.decode().unwrap(), Some(ClientMessage::Shutdown));
}

#[test]
fn news_from_a_newer_daemon_can_be_skipped() {
    let json = br#"{"type":"somethingNew","detail":{"count":1}}"#;
    let mut decoder = FrameDecoder::default();
    decoder.push(&u32::try_from(json.len()).unwrap().to_be_bytes());
    decoder.push(json);
    assert_eq!(decoder.decode().unwrap(), Some(ServerMessage::Unknown));
}

#[test]
fn accepts_only_the_same_major_version() {
    let newer_minor = ProtocolVersion {
        minor: PROTOCOL_VERSION.minor + 1,
        ..PROTOCOL_VERSION
    };
    let newer_major = ProtocolVersion {
        major: PROTOCOL_VERSION.major + 1,
        ..PROTOCOL_VERSION
    };

    assert!(PROTOCOL_VERSION.accepts(newer_minor));
    assert!(!PROTOCOL_VERSION.accepts(newer_major));
}
