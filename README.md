# bounded-json

`bounded-json` is a strict incremental Rust JSON parser designed for fixed live memory. It consumes
caller-provided input and output buffers, retains no input slices, and reports exact resumable
progress across arbitrary buffer boundaries. Successful and failing calls both report their exact
consumed and produced extents, so backpressure and terminal rejection never hide committed bytes.

Object and array breadth is unbounded by parser state. Callers select a fixed maximum nesting
depth, and object names, strings, and exact number spellings are delivered incrementally.

The library target has no third-party dependencies. Its bounded conformance fixtures use
`serde_json` only as a development-time oracle. A dedicated release-mode stress gate incrementally
parses multi-gigabyte logical scalars and whitespace plus a million-member container while asserting
zero parser-time allocation with fixed 64 KiB caller windows.

The authoritative boundary is documented in [`doc/design.md`](doc/design.md).
