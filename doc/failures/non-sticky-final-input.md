# Scope

`bounded-json` end-of-input protocol enforcement during Phase 3 completion review.

# Invalidated Approach

The API documented that callers must keep `end_of_input = true` while resubmitting an unconsumed
suffix of the final window, but the parser treated the flag as call-local state and silently accepted
a later `false`.

# Evidence

The final independent review compared the public method contract with the implemented parser fields
and `ErrorKind`. No sticky final-input state or typed invalid-API-use category existed even though the
design assigned such misuse a bounded error.

# Why It Failed

A safe public API should not silently reinterpret input after the caller has declared the document
final. Relying only on caller discipline contradicted the error taxonomy and made misuse observable
as ordinary streaming behavior rather than a deterministic zero-progress failure.

# Course Correction

The parser latches the first final-input call in one bounded boolean. Any later non-terminal call
that clears the flag fails with `InvalidApiUse` before inspecting input or output and reports zero
consumed and produced extents. Existing completed or failed terminal state retains precedence and
replays unchanged.
