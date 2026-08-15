use bounded_json::{ErrorKind, Event, ParseFailure, Parser, Progress, ScalarKind};

fn assert_terminal_replay<const DEPTH: usize>(parser: &mut Parser<DEPTH>, failure: ParseFailure) {
    let position = parser.position();
    let mut output = [0; 8];
    let repeated = parser
        .advance(b"ignored after terminal failure", &mut output, true)
        .expect_err("terminal parser unexpectedly resumed");
    assert_eq!(repeated.consumed(), 0);
    assert_eq!(repeated.produced(), 0);
    assert_eq!(repeated.error(), failure.error());
    assert_eq!(parser.position(), position);
}

#[test]
fn malformed_number_reports_prefix_input_and_output() {
    let mut parser = Parser::<1>::new();
    let mut output = [0; 8];
    let start = parser.advance(b"123x", &mut output, true).unwrap();
    assert_eq!(start.consumed(), 0);
    assert_eq!(
        start.progress(),
        Progress::Event(Event::ScalarStart(ScalarKind::Number))
    );

    let failure = parser
        .advance(b"123x", &mut output, true)
        .expect_err("malformed number completed");
    assert_eq!(failure.consumed(), 3);
    assert_eq!(failure.produced(), 3);
    assert_eq!(&output[..failure.produced()], b"123");
    assert_eq!(failure.error().kind(), ErrorKind::InvalidNumber);
    assert_eq!(failure.error().position().offset(), 3);
    assert_terminal_replay(&mut parser, failure);
}

#[test]
fn malformed_string_reports_decoded_prefix() {
    let mut parser = Parser::<1>::new();
    let mut output = [0; 8];
    let start = parser.advance(b"\"abc\n", &mut output, true).unwrap();
    assert_eq!(start.consumed(), 1);

    let failure = parser
        .advance(b"abc\n", &mut output, true)
        .expect_err("raw control byte completed");
    assert_eq!(failure.consumed(), 3);
    assert_eq!(failure.produced(), 3);
    assert_eq!(&output[..failure.produced()], b"abc");
    assert_eq!(failure.error().kind(), ErrorKind::UnexpectedByte);
    assert_eq!(failure.error().position().offset(), 4);
    assert_terminal_replay(&mut parser, failure);
}

#[test]
fn invalid_utf8_reports_ascii_output_and_partial_source_prefix() {
    let mut parser = Parser::<1>::new();
    let mut output = [0; 8];
    parser.advance(b"\"", &mut output, false).unwrap();

    let failure = parser
        .advance(b"ab\xf0(", &mut output, true)
        .expect_err("invalid UTF-8 completed");
    assert_eq!(failure.consumed(), 3);
    assert_eq!(failure.produced(), 2);
    assert_eq!(&output[..failure.produced()], b"ab");
    assert_eq!(failure.error().kind(), ErrorKind::InvalidUtf8);
    assert_eq!(failure.error().position().offset(), 4);
    assert_terminal_replay(&mut parser, failure);
}

#[test]
fn invalid_surrogate_reports_all_validated_escape_input() {
    let mut parser = Parser::<1>::new();
    let mut output = [0; 8];
    parser.advance(b"\"", &mut output, false).unwrap();

    let failure = parser
        .advance(br"\ud83d\u0041", &mut output, true)
        .expect_err("invalid surrogate pair completed");
    assert_eq!(failure.consumed(), 12);
    assert_eq!(failure.produced(), 0);
    assert_eq!(failure.error().kind(), ErrorKind::UnpairedSurrogate);
    assert_eq!(failure.error().position().offset(), 13);
    assert_terminal_replay(&mut parser, failure);
}

#[test]
fn malformed_literal_reports_matched_prefix() {
    let mut parser = Parser::<1>::new();
    let mut output = [0; 8];
    let failure = parser
        .advance(b"trux", &mut output, true)
        .expect_err("malformed literal completed");
    assert_eq!(failure.consumed(), 3);
    assert_eq!(failure.produced(), 0);
    assert_eq!(failure.error().kind(), ErrorKind::UnexpectedByte);
    assert_eq!(failure.error().position().offset(), 3);
    assert_terminal_replay(&mut parser, failure);
}

#[test]
fn malformed_structure_reports_leading_whitespace() {
    let mut parser = Parser::<1>::new();
    let mut output = [0; 8];
    let failure = parser
        .advance(b" \r\n?", &mut output, true)
        .expect_err("invalid root completed");
    assert_eq!(failure.consumed(), 3);
    assert_eq!(failure.produced(), 0);
    assert_eq!(failure.error().kind(), ErrorKind::UnexpectedByte);
    assert_eq!(failure.error().position().offset(), 3);
    assert_eq!(failure.error().position().line(), 2);
    assert_eq!(failure.error().position().column(), 1);
    assert_terminal_replay(&mut parser, failure);
}

#[test]
fn trailing_content_reports_only_preceding_whitespace() {
    let mut parser = Parser::<1>::new();
    let mut output = [0; 8];
    let root = parser.advance(b"null", &mut output, false).unwrap();
    assert_eq!(root.progress(), Progress::Event(Event::Null));

    let failure = parser
        .advance(b" \tX", &mut output, true)
        .expect_err("trailing content completed");
    assert_eq!(failure.consumed(), 2);
    assert_eq!(failure.produced(), 0);
    assert_eq!(failure.error().kind(), ErrorKind::TrailingContent);
    assert_eq!(failure.error().position().offset(), 6);
    assert_terminal_replay(&mut parser, failure);
}

#[test]
fn depth_failure_reports_whitespace_but_not_unmatched_opener() {
    let mut parser = Parser::<0>::new();
    let mut output = [0; 8];
    let failure = parser
        .advance(b"  [", &mut output, true)
        .expect_err("excess depth completed");
    assert_eq!(failure.consumed(), 2);
    assert_eq!(failure.produced(), 0);
    assert_eq!(failure.error().kind(), ErrorKind::DepthExceeded);
    assert_eq!(failure.error().position().offset(), 2);
    assert_terminal_replay(&mut parser, failure);
}
