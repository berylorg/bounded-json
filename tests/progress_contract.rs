use bounded_json::{ErrorKind, Event, Parser, Progress, ScalarKind};

#[test]
fn terminal_states_are_stable() {
    let mut parser = Parser::<4>::new();
    let mut output = [0; 4];
    let error = parser.advance(b"+", &mut output, true).unwrap_err();
    assert_eq!(error.error().kind(), ErrorKind::UnexpectedByte);
    assert_eq!(parser.advance(b"0", &mut output, false), Err(error));

    let mut parser = Parser::<4>::new();
    let start = parser.advance(b"\"\"", &mut output, true).unwrap();
    assert_eq!(
        start.progress(),
        Progress::Event(Event::ScalarStart(ScalarKind::String))
    );
    let end = parser.advance(b"\"", &mut output, true).unwrap();
    assert_eq!(
        end.progress(),
        Progress::Event(Event::ScalarEnd(ScalarKind::String))
    );
    let complete = parser.advance(b"", &mut output, true).unwrap();
    assert_eq!(complete.progress(), Progress::Complete);
    assert_eq!(
        parser
            .advance(b"ignored", &mut output, false)
            .unwrap()
            .progress(),
        Progress::Complete
    );
}

#[test]
fn final_input_is_sticky_until_terminal_state() {
    let mut parser = Parser::<4>::new();
    let mut output = [0xa5; 4];
    let start = parser.advance(b"\"abc\"", &mut output, true).unwrap();
    assert_eq!(start.consumed(), 1);
    assert_eq!(
        start.progress(),
        Progress::Event(Event::ScalarStart(ScalarKind::String))
    );

    let failure = parser
        .advance(b"abc\"", &mut output, false)
        .expect_err("final-input downgrade was accepted");
    assert_eq!(failure.consumed(), 0);
    assert_eq!(failure.produced(), 0);
    assert_eq!(failure.error().kind(), ErrorKind::InvalidApiUse);
    assert_eq!(failure.error().position().offset(), 1);
    assert_eq!(output, [0xa5; 4]);

    let repeated = parser.advance(b"abc\"", &mut output, true).unwrap_err();
    assert_eq!(repeated.consumed(), 0);
    assert_eq!(repeated.produced(), 0);
    assert_eq!(repeated.error(), failure.error());
}

#[test]
fn positions_track_unconsumed_bytes() {
    let mut parser = Parser::<4>::new();
    let mut output = [0; 4];
    let need = parser.advance(b" \r\n", &mut output, false).unwrap();
    assert_eq!(need.progress(), Progress::NeedInput);
    assert_eq!(parser.position().offset(), 3);
    assert_eq!(parser.position().line(), 2);
    assert_eq!(parser.position().column(), 1);

    let error = parser.advance(b"?", &mut output, true).unwrap_err();
    assert_eq!(error.error().position(), parser.position());
    assert_eq!(error.error().position().offset(), 3);
}

#[test]
fn parser_size_depends_on_depth_not_input_length() {
    assert!(core::mem::size_of::<Parser<128>>() < 1024);
    assert!(core::mem::size_of::<Parser<1>>() < core::mem::size_of::<Parser<128>>());
}
