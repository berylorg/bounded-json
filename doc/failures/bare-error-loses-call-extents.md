# Scope

`bounded-json` incremental parser failure reporting during Phase 3 completion review.

# Invalidated Approach

The initial public API returned `Result<Step, ParseError>`. Successful progress reported exact
consumed and produced extents through `Step`, while terminal failure returned only bounded error
category and position.

# Evidence

An independent review found that one call may consume a valid scalar or whitespace prefix and write
decoded output before a later byte proves the document malformed. Number, string, literal, and
structural branches then returned bare `ParseError`; invalid-case test helpers discarded the caller
offset and output when receiving `Err`, so the missing extents were not detected.

# Why It Failed

The caller cannot account for or release the exact accepted input/output regions when the failing
call omits those extents. Rearranging individual state-machine branches cannot solve every case:
whitespace has no semantic event, and position overflow or malformed input may occur after any
bounded amount of progress in the current window.

# Course Correction

Every failing call returns a bounded failure envelope with exact per-call consumed and produced
extents plus the terminal `ParseError`. The parser retains only the semantic error. Later calls
return the same error with zero extents, preserving terminal stability without claiming repeated
commitment.

Focused tests cover valid prefixes followed by malformed strings, numbers, literals, structure, and
Unicode. Checked position-overflow propagation receives a direct code-path audit because reaching a
`u64` counter limit is not a bounded integration fixture. `doc/design.md` and Phase 3 of
`doc/plan.md` own the corrected target and implementation sequence.
