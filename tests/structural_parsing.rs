mod support;

use bounded_json::{ContainerKind, ErrorKind, Event, Parser, Progress, ScalarKind};
use support::{
    Scalar, parse_document_at_every_split, parse_parts, parse_parts_with_depth,
    reject_at_every_split,
};

#[test]
fn nested_structure_and_names_resume_at_every_split() {
    let input = br#"{"na\u006de":[true,null,{"x":"\u20ac"}],"n":-12.5e+2}"#;
    parse_document_at_every_split(input);

    let parsed = parse_parts(&[input], 4).unwrap();
    assert_eq!(
        parsed.scalars,
        [
            Scalar {
                kind: ScalarKind::Name,
                bytes: b"name".to_vec(),
            },
            Scalar {
                kind: ScalarKind::Name,
                bytes: b"x".to_vec(),
            },
            Scalar {
                kind: ScalarKind::String,
                bytes: "€".as_bytes().to_vec(),
            },
            Scalar {
                kind: ScalarKind::Name,
                bytes: b"n".to_vec(),
            },
            Scalar {
                kind: ScalarKind::Number,
                bytes: b"-12.5e+2".to_vec(),
            },
        ]
    );

    let structure: Vec<_> = parsed
        .events
        .into_iter()
        .filter(|event| {
            matches!(
                event,
                Event::ContainerStart(_) | Event::ContainerEnd(_) | Event::Boolean(_) | Event::Null
            )
        })
        .collect();
    assert_eq!(
        structure,
        [
            Event::ContainerStart(ContainerKind::Object),
            Event::ContainerStart(ContainerKind::Array),
            Event::Boolean(true),
            Event::Null,
            Event::ContainerStart(ContainerKind::Object),
            Event::ContainerEnd(ContainerKind::Object),
            Event::ContainerEnd(ContainerKind::Array),
            Event::ContainerEnd(ContainerKind::Object),
        ]
    );
}

#[test]
fn empty_and_broad_containers_use_only_depth_capacity() {
    for input in [&b"{}"[..], &b"[]"[..], &b" { \r\n } "[..], &b"[ ]"[..]] {
        parse_document_at_every_split(input);
    }

    let mut broad = Vec::from(&b"["[..]);
    for index in 0..4_096 {
        if index != 0 {
            broad.push(b',');
        }
        broad.extend_from_slice(b"null");
    }
    broad.push(b']');

    let parsed = parse_parts_with_depth::<1>(&[&broad], 4).unwrap();
    assert_eq!(
        parsed
            .events
            .iter()
            .filter(|event| matches!(event, Event::Null))
            .count(),
        4_096
    );

    let mut broad_object = Vec::from(&b"{"[..]);
    for index in 0..4_096 {
        if index != 0 {
            broad_object.push(b',');
        }
        broad_object.extend_from_slice(b"\"k\":0");
    }
    broad_object.push(b'}');
    let parsed = parse_parts_with_depth::<1>(&[&broad_object], 4).unwrap();
    assert_eq!(
        parsed
            .scalars
            .iter()
            .filter(|scalar| scalar.kind == ScalarKind::Name)
            .count(),
        4_096
    );
}

#[test]
fn depth_exhaustion_does_not_consume_unmatched_container_start() {
    let mut parser = Parser::<2>::new();
    let mut output = [0; 4];

    let outer = parser.advance(b"[[[", &mut output, true).unwrap();
    assert_eq!(
        outer.progress(),
        Progress::Event(Event::ContainerStart(ContainerKind::Array))
    );
    assert_eq!(outer.consumed(), 1);

    let inner = parser.advance(b"[[", &mut output, true).unwrap();
    assert_eq!(
        inner.progress(),
        Progress::Event(Event::ContainerStart(ContainerKind::Array))
    );
    assert_eq!(inner.consumed(), 1);

    let error = parser.advance(b"[", &mut output, true).unwrap_err();
    assert_eq!(error.error().kind(), ErrorKind::DepthExceeded);
    assert_eq!(error.error().position().offset(), 2);
    assert_eq!(parser.position().offset(), 2);

    let mut scalar_only = Parser::<0>::new();
    let event = scalar_only.advance(b"true", &mut output, true).unwrap();
    assert_eq!(event.progress(), Progress::Event(Event::Boolean(true)));

    let mut no_containers = Parser::<0>::new();
    let error = no_containers.advance(b"{", &mut output, true).unwrap_err();
    assert_eq!(error.error().kind(), ErrorKind::DepthExceeded);
    assert_eq!(error.error().position().offset(), 0);
}

#[test]
fn selected_capacity_accepts_its_exact_nesting_depth() {
    let mut deep = vec![b'['; 128];
    deep.extend(core::iter::repeat_n(b']', 128));

    let parsed = parse_parts_with_depth::<128>(&[&deep], 4).unwrap();
    assert_eq!(
        parsed
            .events
            .iter()
            .filter(|event| matches!(event, Event::ContainerStart(ContainerKind::Array)))
            .count(),
        128
    );
    assert_eq!(
        parsed
            .events
            .iter()
            .filter(|event| matches!(event, Event::ContainerEnd(ContainerKind::Array)))
            .count(),
        128
    );
}

#[test]
fn malformed_separators_and_mismatched_containers_fail_at_every_split() {
    for input in [
        &b"[1,]"[..],
        &b"[1 2]"[..],
        &b"[,1]"[..],
        &b"[}"[..],
        &b"{\"a\",1}"[..],
        &b"{\"a\":}"[..],
        &b"{\"a\":1,}"[..],
        &b"{\"a\"::1}"[..],
        &b"{\"a\":1 \"b\":2}"[..],
        &b"{,\"a\":1}"[..],
        &b"{\"a\":1]"[..],
    ] {
        reject_at_every_split(input);
    }
}

#[test]
fn incomplete_containers_and_extra_roots_fail_at_every_split() {
    for input in [
        &b"["[..],
        &b"[[ ]"[..],
        &b"[1,"[..],
        &b"{"[..],
        &b"{\"a\""[..],
        &b"{\"a\":"[..],
        &b"{\"a\":1"[..],
        &b"{}[]"[..],
        &b"[] true"[..],
    ] {
        reject_at_every_split(input);
    }
}
