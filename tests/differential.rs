mod support;

use bounded_json::{ContainerKind, Event, ParseError, Parser, Progress, ScalarKind};
use serde_json::{Map, Value};
use support::{Parsed, Scalar, parse_parts};

#[derive(Debug)]
enum Container {
    Array(Vec<Value>),
    Object {
        entries: Map<String, Value>,
        pending_name: Option<String>,
    },
}

#[derive(Default)]
struct Model {
    containers: Vec<Container>,
    root: Option<Value>,
}

impl Model {
    fn push_value(&mut self, value: Value) {
        match self.containers.last_mut() {
            Some(Container::Array(values)) => values.push(value),
            Some(Container::Object {
                entries,
                pending_name,
            }) => {
                let name = pending_name
                    .take()
                    .expect("object value completed without a name");
                assert!(
                    entries.insert(name, value).is_none(),
                    "duplicate fixture name"
                );
            }
            None => assert!(self.root.replace(value).is_none(), "multiple root values"),
        }
    }

    fn push_name(&mut self, name: String) {
        let Some(Container::Object { pending_name, .. }) = self.containers.last_mut() else {
            panic!("name completed outside an object");
        };
        assert!(
            pending_name.replace(name).is_none(),
            "unconsumed object name"
        );
    }

    fn start_container(&mut self, kind: ContainerKind) {
        self.containers.push(match kind {
            ContainerKind::Array => Container::Array(Vec::new()),
            ContainerKind::Object => Container::Object {
                entries: Map::new(),
                pending_name: None,
            },
        });
    }

    fn end_container(&mut self, kind: ContainerKind) {
        let value = match (kind, self.containers.pop()) {
            (ContainerKind::Array, Some(Container::Array(values))) => Value::Array(values),
            (
                ContainerKind::Object,
                Some(Container::Object {
                    entries,
                    pending_name: None,
                }),
            ) => Value::Object(entries),
            _ => panic!("container lifecycle mismatch"),
        };
        self.push_value(value);
    }
}

fn scalar_value(scalar: &Scalar) -> Value {
    match scalar.kind {
        ScalarKind::String => Value::String(
            String::from_utf8(scalar.bytes.clone()).expect("parser emitted invalid UTF-8"),
        ),
        ScalarKind::Number => {
            serde_json::from_slice(&scalar.bytes).expect("parser emitted an invalid fixture number")
        }
        ScalarKind::Name => panic!("object name requested as a value"),
    }
}

fn materialize(parsed: &Parsed) -> Value {
    let mut model = Model::default();
    let mut scalar_index = 0;
    let mut active_scalar = None;

    for event in &parsed.events {
        match *event {
            Event::ContainerStart(kind) => model.start_container(kind),
            Event::ContainerEnd(kind) => model.end_container(kind),
            Event::ScalarStart(kind) => {
                assert!(active_scalar.is_none(), "overlapping scalar lifecycles");
                let scalar = parsed
                    .scalars
                    .get(scalar_index)
                    .expect("missing reconstructed scalar");
                assert_eq!(scalar.kind, kind);
                active_scalar = Some(scalar);
                scalar_index += 1;
            }
            Event::ScalarFragment(kind) => {
                assert_eq!(active_scalar.expect("fragment without start").kind, kind);
            }
            Event::ScalarEnd(kind) => {
                let scalar = active_scalar.take().expect("end without start");
                assert_eq!(scalar.kind, kind);
                match kind {
                    ScalarKind::Name => model.push_name(
                        String::from_utf8(scalar.bytes.clone())
                            .expect("parser emitted invalid UTF-8 name"),
                    ),
                    ScalarKind::String | ScalarKind::Number => {
                        model.push_value(scalar_value(scalar));
                    }
                }
            }
            Event::Boolean(value) => model.push_value(Value::Bool(value)),
            Event::Null => model.push_value(Value::Null),
        }
    }

    assert!(active_scalar.is_none());
    assert_eq!(scalar_index, parsed.scalars.len());
    assert!(model.containers.is_empty());
    model.root.expect("missing root value")
}

fn assert_valid_at_every_split(input: &[u8]) {
    let oracle: Value = serde_json::from_slice(input).expect("oracle rejected valid fixture");
    let baseline = parse_parts(&[input], 4).expect("baseline parser rejected valid fixture");
    let baseline_events = normalized_events(&baseline);
    for split in 0..=input.len() {
        for output_capacity in [4, 5, 8, 17] {
            let parsed = parse_parts(&[&input[..split], &input[split..]], output_capacity)
                .unwrap_or_else(|error| panic!("split {split}, output {output_capacity}: {error}"));
            assert_eq!(
                parsed.scalars, baseline.scalars,
                "split {split}, output {output_capacity}: scalar reconstruction"
            );
            assert_eq!(
                normalized_events(&parsed),
                baseline_events,
                "split {split}, output {output_capacity}: normalized events"
            );
            assert_eq!(
                materialize(&parsed),
                oracle,
                "split {split}, output {output_capacity}"
            );
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Rejection {
    error: ParseError,
    scalar_prefix: Vec<u8>,
}

fn rejection_trace(parts: &[&[u8]], output_capacity: usize) -> Rejection {
    const UNTOUCHED: u8 = 0xa5;

    let mut parser = Parser::<128>::new();
    let mut accepted = 0_u64;
    let mut scalar_prefix = Vec::new();

    for (part_index, part) in parts.iter().enumerate() {
        let final_part = part_index + 1 == parts.len();
        let mut offset = 0;
        loop {
            let mut output = vec![UNTOUCHED; output_capacity];
            match parser.advance(&part[offset..], &mut output, final_part) {
                Ok(step) => {
                    offset += step.consumed();
                    accepted += step.consumed() as u64;
                    scalar_prefix.extend_from_slice(&output[..step.produced()]);
                    assert!(
                        output[step.produced()..]
                            .iter()
                            .all(|byte| *byte == UNTOUCHED)
                    );
                    match step.progress() {
                        Progress::Event(_) => {}
                        Progress::NeedInput => {
                            assert_eq!(offset, part.len());
                            assert!(!final_part);
                            break;
                        }
                        Progress::NeedOutput => panic!("fixture output cannot make progress"),
                        Progress::Complete => panic!("invalid fixture completed"),
                    }
                }
                Err(failure) => {
                    assert!(failure.consumed() <= part.len() - offset);
                    assert!(failure.produced() <= output_capacity);
                    accepted += failure.consumed() as u64;
                    scalar_prefix.extend_from_slice(&output[..failure.produced()]);
                    assert!(
                        output[failure.produced()..]
                            .iter()
                            .all(|byte| *byte == UNTOUCHED)
                    );
                    assert_eq!(accepted, failure.error().position().offset());
                    return Rejection {
                        error: failure.error(),
                        scalar_prefix,
                    };
                }
            }
        }
    }

    panic!("invalid fixture did not fail")
}

fn assert_rejected_at_every_split(input: &[u8]) {
    assert!(
        serde_json::from_slice::<Value>(input).is_err(),
        "oracle accepted invalid fixture: {input:?}"
    );
    let expected = rejection_trace(&[input], 4);
    for split in 0..=input.len() {
        for output_capacity in [4, 7] {
            let actual = rejection_trace(&[&input[..split], &input[split..]], output_capacity);
            assert_eq!(
                actual, expected,
                "split {split}, output {output_capacity}: {input:?}"
            );
        }
    }
}

fn normalized_events(parsed: &Parsed) -> Vec<Event> {
    parsed
        .events
        .iter()
        .copied()
        .filter(|event| !matches!(event, Event::ScalarFragment(_)))
        .collect()
}

#[test]
fn established_parser_agrees_on_bounded_valid_fixtures() {
    let fixtures: &[&[u8]] = &[
        b"null",
        b"true",
        b"false",
        b"0",
        b"-0",
        b"18446744073709551615",
        b"-12.5e+2",
        b"6.022E23",
        br#""""#,
        br#""plain ASCII""#,
        br#""quote: \" slash: \\ solidus: \/""#,
        br#""controls: \b\f\n\r\t""#,
        br#""unicode: \u0041\u20ac\ud83d\ude03""#,
        b"\"direct: \xe2\x82\xac \xf0\x9f\x98\x83\"",
        b"[]",
        b"{}",
        br#"[null,true,false,0,-12.5e+2,"x",[],{}]"#,
        br#"{"":"empty","a":1,"array":[1,2,3],"object":{"ok":true}}"#,
        br#"{"escaped\nname":"line\nvalue","unicode":"\ud83d\ude03"}"#,
        b" \r\n\t [ { \"a\" : [ ] } , false ] \n",
    ];

    for fixture in fixtures {
        assert_valid_at_every_split(fixture);
    }
}

#[test]
fn established_parser_agrees_on_bounded_invalid_fixtures() {
    let fixtures: &[&[u8]] = &[
        b"",
        b" \r\n\t ",
        b"01",
        b"-",
        b"1.",
        b"1e",
        b"1e+",
        b"tru",
        b"nulx",
        br#""unterminated"#,
        br#""bad \x escape""#,
        br#""\ud800""#,
        br#""\udc00""#,
        b"\"line\nfeed\"",
        b"\"\xc0\xaf\"",
        b"[1,]",
        br#"{"a":1,}"#,
        br#"{"a" 1}"#,
        br#"{"a":}"#,
        b"{]",
        b"[}",
        b"true false",
        br#"["a" "b"]"#,
        br#"{"a":1 "b":2}"#,
        b"[1",
        br#"{"a":"#,
    ];

    for fixture in fixtures {
        assert_rejected_at_every_split(fixture);
    }
}
