#![allow(dead_code)]

use bounded_json::{Event, ParseFailure, Parser, Progress, ScalarKind};

#[derive(Debug, Eq, PartialEq)]
pub struct Parsed {
    pub events: Vec<Event>,
    pub scalar: Vec<u8>,
    pub scalars: Vec<Scalar>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Scalar {
    pub kind: ScalarKind,
    pub bytes: Vec<u8>,
}

pub fn parse_parts(parts: &[&[u8]], output_capacity: usize) -> Result<Parsed, ParseFailure> {
    parse_parts_with_depth::<128>(parts, output_capacity)
}

pub fn parse_parts_with_depth<const DEPTH: usize>(
    parts: &[&[u8]],
    output_capacity: usize,
) -> Result<Parsed, ParseFailure> {
    let mut parser = Parser::<DEPTH>::new();
    let mut parsed = Parsed {
        events: Vec::new(),
        scalar: Vec::new(),
        scalars: Vec::new(),
    };
    let mut active_scalar = None;

    for (part_index, part) in parts.iter().enumerate() {
        let final_part = part_index + 1 == parts.len();
        let mut offset = 0;
        let mut calls = 0;
        loop {
            calls += 1;
            assert!(calls < part.len().saturating_mul(4).saturating_add(32));
            let mut output = vec![0; output_capacity];
            let step = parser.advance(&part[offset..], &mut output, final_part)?;
            offset += step.consumed();
            let produced = &output[..step.produced()];
            parsed.scalar.extend_from_slice(produced);

            match step.progress() {
                Progress::Event(event) => {
                    match event {
                        Event::ScalarStart(kind) => {
                            assert!(active_scalar.is_none());
                            parsed.scalars.push(Scalar {
                                kind,
                                bytes: Vec::new(),
                            });
                            active_scalar = Some(parsed.scalars.len() - 1);
                        }
                        Event::ScalarFragment(kind) => {
                            let active = active_scalar.expect("fragment without scalar start");
                            assert_eq!(parsed.scalars[active].kind, kind);
                            parsed.scalars[active].bytes.extend_from_slice(produced);
                        }
                        Event::ScalarEnd(kind) => {
                            let active = active_scalar.take().expect("end without scalar start");
                            assert_eq!(parsed.scalars[active].kind, kind);
                        }
                        _ => assert!(produced.is_empty()),
                    }
                    parsed.events.push(event);
                }
                Progress::NeedInput => {
                    assert_eq!(offset, part.len());
                    assert!(!final_part);
                    break;
                }
                Progress::NeedOutput => panic!("test output capacity did not permit progress"),
                Progress::Complete => {
                    assert!(final_part);
                    assert_eq!(offset, part.len());
                    assert!(active_scalar.is_none());
                    return Ok(parsed);
                }
            }
        }
    }

    panic!("final input did not complete")
}

pub fn parse_document_at_every_split(input: &[u8]) {
    let expected = parse_parts(&[input], 4).unwrap();
    let expected_events = significant_events(&expected.events);
    for split in 0..=input.len() {
        for output_capacity in [4, 5, 8] {
            let parsed = parse_parts(&[&input[..split], &input[split..]], output_capacity)
                .unwrap_or_else(|error| panic!("split {split}, output {output_capacity}: {error}"));
            assert_eq!(
                parsed.scalars, expected.scalars,
                "split {split}, output {output_capacity}"
            );
            assert_eq!(
                significant_events(&parsed.events),
                expected_events,
                "split {split}, output {output_capacity}"
            );
        }
    }
}

fn significant_events(events: &[Event]) -> Vec<Event> {
    events
        .iter()
        .copied()
        .filter(|event| !matches!(event, Event::ScalarFragment(_)))
        .collect()
}

pub fn reject_at_every_split(input: &[u8]) {
    for split in 0..=input.len() {
        let error = parse_parts(&[&input[..split], &input[split..]], 4)
            .expect_err("malformed document unexpectedly completed");
        assert!(
            matches!(
                error.error().kind(),
                bounded_json::ErrorKind::UnexpectedByte
                    | bounded_json::ErrorKind::IncompleteDocument
                    | bounded_json::ErrorKind::TrailingContent
                    | bounded_json::ErrorKind::InvalidNumber
            ),
            "split {split}: {error}"
        );
    }
}

pub fn parse_at_every_split(input: &[u8], expected: &[u8]) {
    for split in 0..=input.len() {
        for output_capacity in [4, 5, 8] {
            let parsed = parse_parts(&[&input[..split], &input[split..]], output_capacity)
                .unwrap_or_else(|error| panic!("split {split}, output {output_capacity}: {error}"));
            assert_eq!(parsed.scalar, expected, "split {split}");
        }
    }
}
