mod support;

use bounded_json::{ErrorKind, Event, Parser, Progress, ScalarKind};
use support::{parse_at_every_split, parse_parts};

#[test]
fn strings_resume_at_every_input_and_output_boundary() {
    parse_at_every_split(br#""plain""#, b"plain");
    parse_at_every_split(
        br#""line\nquote\"slash\\solidus\/tab\t""#,
        b"line\nquote\"slash\\solidus/tab\t",
    );
    parse_at_every_split(br#""\u20ac""#, b"\xe2\x82\xac");
    parse_at_every_split(br#""\uD83D\uDE00""#, b"\xf0\x9f\x98\x80");
    parse_at_every_split(
        b"\"\xe2\x82\xac\xf0\x9f\x98\x80\"",
        b"\xe2\x82\xac\xf0\x9f\x98\x80",
    );
}

#[test]
fn scalar_events_delimit_decoded_fragments() {
    let parsed = parse_parts(&[br#""abcdef""#], 4).unwrap();
    assert_eq!(parsed.scalar, b"abcdef");
    assert_eq!(
        parsed.events,
        [
            Event::ScalarStart(ScalarKind::String),
            Event::ScalarFragment(ScalarKind::String),
            Event::ScalarFragment(ScalarKind::String),
            Event::ScalarEnd(ScalarKind::String),
        ]
    );
}

#[test]
fn undersized_output_preserves_one_pending_scalar() {
    let mut parser = Parser::<8>::new();
    let mut tiny = [0; 1];

    let start = parser.advance(br#""\u20ac""#, &mut tiny, true).unwrap();
    assert_eq!(
        start.progress(),
        Progress::Event(Event::ScalarStart(ScalarKind::String))
    );
    assert_eq!(start.consumed(), 1);

    let pressure = parser
        .advance(&br#""\u20ac""#[1..], &mut tiny, true)
        .unwrap();
    assert_eq!(pressure.progress(), Progress::NeedOutput);
    assert_eq!(pressure.consumed(), 6);
    assert_eq!(pressure.produced(), 0);

    let mut output = [0; 4];
    let fragment = parser.advance(b"\"", &mut output, true).unwrap();
    assert_eq!(fragment.consumed(), 0);
    assert_eq!(fragment.produced(), 3);
    assert_eq!(&output[..3], b"\xe2\x82\xac");
}

#[test]
fn malformed_strings_fail_terminally() {
    for (input, kind) in [
        (&br#""\x""#[..], ErrorKind::InvalidEscape),
        (&br#""\uDEAD""#[..], ErrorKind::UnpairedSurrogate),
        (&b"\"\xf0\x80\x80\x80\""[..], ErrorKind::InvalidUtf8),
        (&b"\"line\nfeed\""[..], ErrorKind::UnexpectedByte),
    ] {
        let error = parse_parts(&[input], 4).unwrap_err();
        assert_eq!(error.error().kind(), kind);
    }
}
