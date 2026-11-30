use super::*;

#[test]
fn reads_each_frame_and_distinguishes_truncation_from_eof() {
    let first = encode(&Input::Request {
        id: 12,
        command: "read",
        trace: None,
    })
    .unwrap();
    let second = encode(&Input::<String>::Cancel { id: 12 }).unwrap();
    let frames = [first, second].concat();
    let mut input = frames.as_slice();
    assert!(
        matches!(read::<Input<String>>(&mut input).unwrap(), Some(Input::Request { id: 12, command, .. }) if command == "read")
    );
    assert!(matches!(
        read::<Input<String>>(&mut input).unwrap(),
        Some(Input::Cancel { id: 12 })
    ));
    assert!(read::<Input<String>>(&mut input).unwrap().is_none());
    let mut input = &frames[..3];
    assert_eq!(
        read::<Input<String>>(&mut input).err().unwrap().kind(),
        io::ErrorKind::UnexpectedEof
    );
}

#[test]
fn rejects_an_oversized_frame_before_reading_it() {
    let header = ((MAX_FRAME + 1) as u32).to_le_bytes();
    assert_eq!(
        read::<Input<()>>(&mut header.as_slice())
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn request_and_reply_frames_preserve_trace_context() {
    let trace = TraceContext::from_parts(uuid::Uuid::from_u128(7), 9, Some(3));
    let frame = encode(&Input::Request {
        id: 21,
        command: "run".to_owned(),
        trace: Some(trace),
    })
    .unwrap();
    let Some(Input::Request {
        id: 21,
        trace: decoded,
        ..
    }) = read::<Input<String>>(&mut frame.as_slice()).unwrap()
    else {
        panic!("expected a traced request");
    };
    assert_eq!(decoded, Some(trace));

    let frame = encode(&Output::Event {
        id: 21,
        reply: "ok".to_owned(),
        trace: Some(trace),
    })
    .unwrap();
    let Some(Output::Event { trace: decoded, .. }) =
        read::<Output<String>>(&mut frame.as_slice()).unwrap()
    else {
        panic!("expected a traced reply");
    };
    assert_eq!(decoded, Some(trace));
}
