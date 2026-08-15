# Goals

Provide a reusable Rust JSON parser whose live memory is independent of input length, scalar
length, and container breadth.

Preserve strict syntax, Unicode correctness, exact byte commitment, and deterministic resumption
across arbitrary input and output buffer boundaries.

## Non-goals

- Building a JSON DOM, generic value tree, object mapper, schema language, or Serde adapter.
- Owning files, sockets, async runtimes, buffering, allocation policy, or application backpressure.
- Preserving insignificant whitespace or original string-escape spelling for round trips.
- Interpreting object names, number meanings, duplicate-name policy, or application schemas.
- Supporting JSON5, comments, trailing commas, error recovery, or partial-success parsing.

# Decisions

## Project Boundary

- `bounded-json` is an independent library project with no application or protocol dependencies.
- The public parser consumes only caller-provided byte slices, decoded-output storage, and fixed
  structural capacity. It performs no content-sized allocation and retains no caller input or
  output slice after a call.
- The library owns JSON lexical recognition, container grammar, UTF-8 validation, escape and
  surrogate decoding, scalar boundaries, and exact document completion.
- Callers own I/O, page admission, scheduling, schema interpretation, durable staging, and retry or
  cancellation policy.

## Progress Contract

- One `advance` call receives an input slice, an output slice, and whether the supplied input ends
  the document. Success and failure results both return exact consumed and produced byte counts.
- Progress reports one structural or scalar event, `NeedInput`, `NeedOutput`, `Complete`, or one
  terminal typed error. The parser never asks for more input while unreported input remains and
  never asks for output unless scalar progress is blocked on output capacity.
- Input is committed only when its meaning is either represented by returned output/events or by
  statically bounded parser state. A retry never repeats or omits an accepted byte.
- A failing call returns a bounded failure envelope containing its exact per-call consumed and
  produced extents plus the terminal parse error. The parser retains only the terminal parse error;
  later calls reproduce that error with zero extents because they commit no additional bytes.
- Callers that may receive strings provide at least the exported four-byte minimum output capacity,
  allowing one decoded Unicode scalar to remain indivisible. Smaller or empty output is valid only
  while processing progress that cannot emit scalar bytes.
- The parser may retain only bounded partial-token facts, including UTF-8 prefix bytes, escape
  digits, one surrogate half, a pending decoded scalar, number syntax state, position counters, and
  the caller-selected structural stack.
- End-of-input is explicit. Exhausting a non-final slice is not document completion, while a final
  slice rejects incomplete scalars, containers, or trailing non-whitespace bytes.
- The first `end_of_input = true` call latches final-input state. Any later non-terminal call with
  `end_of_input = false` fails as invalid API use with zero extents before inspecting caller buffers;
  already completed or failed terminal state keeps its normal stable replay behavior.

## Event And Scalar Model

- Structural events identify object and array start and end in source order.
- Scalar lifecycle events distinguish object names, string values, numbers, booleans, and null.
- Name and string fragments are decoded valid UTF-8 written into caller output. No fragment splits
  a Unicode scalar value.
- Number fragments preserve the exact validated source spelling in caller output. Numeric range,
  precision, and application conversion remain caller policy.
- Scalar-fragment count and extent reflect caller input/output pressure and are not semantic.
  Reconstructed scalar bytes and the normalized non-fragment event order remain identical across
  fragmentation strategies.
- Object names are emitted in order but are not accumulated. Duplicate detection belongs to a
  schema consumer or another explicitly bounded external authority.
- Whitespace is validated and consumed without events or output.

## Structural Capacity

- Container breadth and scalar length do not consume structural slots.
- Nesting uses caller-selected fixed capacity. Entering a container beyond that capacity returns a
  typed depth error before allocating or consuming the unmatched container start.
- Arbitrary nesting depth is not claimed: validating unmatched container ancestry requires state
  proportional to depth unless a caller supplies external storage.

## Errors And Terminal State

- Errors distinguish malformed syntax, invalid UTF-8, invalid escape or surrogate structure,
  depth exhaustion, position overflow, incomplete final input, trailing content, and invalid API
  use where the type system cannot prevent it.
- Errors contain bounded position and category data only. They never retain input content.
- Syntax failure and successful completion are terminal. Subsequent calls reproduce terminal state
  without consuming or producing bytes; a repeated failure therefore preserves error category and
  position while reporting zero per-call extents.

## Verification

- Tests cover every split point for representative valid and invalid documents, including every
  UTF-8 byte, escape digit, surrogate half, number component, separator, and container boundary.
- Output capacities from four bytes upward prove exact resumption and decoded equality; smaller
  buffers prove deterministic pressure without input loss.
- Bounded fixtures are checked differentially against an independent established JSON parser, while
  this project remains responsible for its own edge and invalid-input expectations.
- Synthetic enormous scalars and broad containers are generated incrementally and prove constant
  parser residency and stable caller-buffer bounds rather than allocating the logical input.
