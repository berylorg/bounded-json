mod support;

use bounded_json::{ErrorKind, Event, ScalarKind};
use support::{parse_at_every_split, parse_parts};

#[test]
fn numbers_resume_without_changing_source_spelling() {
    for number in [
        "0",
        "-0",
        "17",
        "-9223372036854775809",
        "0.125",
        "1e9",
        "-3.141592653589793238462643383279e-99999",
    ] {
        parse_at_every_split(number.as_bytes(), number.as_bytes());
    }
}

#[test]
fn number_events_enclose_all_fragments() {
    let parsed = parse_parts(&[b"123456"], 4).unwrap();
    assert_eq!(parsed.scalar, b"123456");
    assert_eq!(
        parsed.events,
        [
            Event::ScalarStart(ScalarKind::Number),
            Event::ScalarFragment(ScalarKind::Number),
            Event::ScalarFragment(ScalarKind::Number),
            Event::ScalarEnd(ScalarKind::Number),
        ]
    );
}

#[test]
fn malformed_numbers_fail_closed() {
    for input in [
        &b"01"[..],
        &b"-"[..],
        &b"1."[..],
        &b"1e"[..],
        &b"1e+"[..],
        &b"+1"[..],
        &b"1x"[..],
    ] {
        let error = parse_parts(&[input], 4).unwrap_err();
        assert!(matches!(
            error.error().kind(),
            ErrorKind::InvalidNumber | ErrorKind::IncompleteDocument | ErrorKind::UnexpectedByte
        ));
    }
}

#[test]
fn literals_and_whitespace_complete_exactly() {
    let truth = parse_parts(&[b" \r\ntrue\t"], 4).unwrap();
    assert_eq!(truth.events, [Event::Boolean(true)]);
    assert!(truth.scalar.is_empty());

    let falsity = parse_parts(&[b"false"], 4).unwrap();
    assert_eq!(falsity.events, [Event::Boolean(false)]);

    let null = parse_parts(&[b"null"], 4).unwrap();
    assert_eq!(null.events, [Event::Null]);

    for literal in [&b"true"[..], &b"false"[..], &b"null"[..]] {
        for split in 0..=literal.len() {
            parse_parts(&[&literal[..split], &literal[split..]], 4).unwrap();
        }
    }
}

#[test]
fn trailing_content_is_rejected() {
    for input in [&b"true false"[..], &b"\"x\"[]"[..], &b"0x"[..]] {
        let error = parse_parts(&[input], 4).unwrap_err();
        assert!(matches!(
            error.error().kind(),
            ErrorKind::TrailingContent | ErrorKind::InvalidNumber
        ));
    }
}
