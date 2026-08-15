//! Fixed-residency strict streaming JSON parsing.
//!
//! `bounded-json` consumes caller-provided input and output slices and retains
//! neither across calls. Every operation reports exact byte commitment plus a
//! resumable progress state. The parser allocates no content-sized storage.
//! `Parser`'s const parameter is the maximum live object/array nesting depth;
//! entering one container beyond it fails before consuming the opening byte.
//! Object names and string/number values arrive through scalar lifecycle events,
//! while container breadth does not add parser state.
//! Failing calls return [`ParseFailure`] with exact per-call input and output
//! commitment plus a stable bounded [`ParseError`].
//!
//! # Example
//!
//! ```
//! use bounded_json::{Parser, Progress};
//!
//! let input = br#""hello""#;
//! let mut parser = Parser::<8>::new();
//! let mut input_offset = 0;
//! let mut decoded = [0; 5];
//! let mut decoded_len = 0;
//!
//! loop {
//!     let mut output = [0; 4];
//!     let step = parser.advance(&input[input_offset..], &mut output, true)?;
//!     input_offset += step.consumed();
//!     decoded[decoded_len..decoded_len + step.produced()]
//!         .copy_from_slice(&output[..step.produced()]);
//!     decoded_len += step.produced();
//!     match step.progress() {
//!         Progress::Complete => break,
//!         Progress::NeedInput | Progress::NeedOutput => unreachable!(),
//!         Progress::Event(_) => {}
//!     }
//! }
//!
//! assert_eq!(&decoded, b"hello");
//! # Ok::<(), bounded_json::ParseFailure>(())
//! ```
#![forbid(unsafe_code)]

mod number;
mod parser;
mod string;
mod types;

pub use parser::Parser;
pub use types::{
    ContainerKind, ErrorKind, Event, MIN_OUTPUT_CAPACITY, ParseError, ParseFailure, Position,
    Progress, ScalarKind, Step,
};
