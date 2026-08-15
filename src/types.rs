/// Minimum output capacity that can hold one decoded Unicode scalar value.
pub const MIN_OUTPUT_CAPACITY: usize = 4;

/// Exact byte-oriented position of the next unconsumed input byte.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Position {
    offset: u64,
    line: u64,
    column: u64,
}

impl Position {
    pub(crate) const START: Self = Self {
        offset: 0,
        line: 1,
        column: 1,
    };

    /// Zero-based byte offset.
    #[must_use]
    pub const fn offset(self) -> u64 {
        self.offset
    }

    /// One-based line number.
    #[must_use]
    pub const fn line(self) -> u64 {
        self.line
    }

    /// One-based byte column.
    #[must_use]
    pub const fn column(self) -> u64 {
        self.column
    }

    pub(crate) fn advance(&mut self, byte: u8) -> bool {
        let Some(offset) = self.offset.checked_add(1) else {
            return false;
        };
        let (line, column) = if byte == b'\n' {
            let Some(line) = self.line.checked_add(1) else {
                return false;
            };
            (line, 1)
        } else {
            let Some(column) = self.column.checked_add(1) else {
                return false;
            };
            (self.line, column)
        };
        *self = Self {
            offset,
            line,
            column,
        };
        true
    }
}

/// JSON container kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContainerKind {
    Object,
    Array,
}

/// JSON scalar kind whose bytes may be emitted incrementally.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScalarKind {
    Name,
    String,
    Number,
}

/// One ordered semantic parser event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    ContainerStart(ContainerKind),
    ContainerEnd(ContainerKind),
    ScalarStart(ScalarKind),
    ScalarFragment(ScalarKind),
    ScalarEnd(ScalarKind),
    Boolean(bool),
    Null,
}

/// Why a parser operation stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress {
    Event(Event),
    NeedInput,
    NeedOutput,
    Complete,
}

/// Exact progress made by one parser operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Step {
    consumed: usize,
    produced: usize,
    progress: Progress,
}

impl Step {
    pub(crate) const fn new(consumed: usize, produced: usize, progress: Progress) -> Self {
        Self {
            consumed,
            produced,
            progress,
        }
    }

    #[must_use]
    pub const fn consumed(self) -> usize {
        self.consumed
    }

    #[must_use]
    pub const fn produced(self) -> usize {
        self.produced
    }

    #[must_use]
    pub const fn progress(self) -> Progress {
        self.progress
    }
}

/// Bounded terminal parser error category.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorKind {
    UnexpectedByte,
    InvalidUtf8,
    InvalidEscape,
    UnpairedSurrogate,
    InvalidNumber,
    DepthExceeded,
    IncompleteDocument,
    TrailingContent,
    PositionOverflow,
    InvalidApiUse,
}

/// Terminal parser failure with the position of the offending or missing byte.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParseError {
    kind: ErrorKind,
    position: Position,
}

impl ParseError {
    pub(crate) const fn new(kind: ErrorKind, position: Position) -> Self {
        Self { kind, position }
    }

    #[must_use]
    pub const fn kind(self) -> ErrorKind {
        self.kind
    }

    #[must_use]
    pub const fn position(self) -> Position {
        self.position
    }
}

impl core::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            formatter,
            "JSON parse error {:?} at byte {}, line {}, column {}",
            self.kind, self.position.offset, self.position.line, self.position.column
        )
    }
}

impl std::error::Error for ParseError {}

/// One terminal failing call with exact per-call byte commitment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParseFailure {
    consumed: usize,
    produced: usize,
    error: ParseError,
}

impl ParseFailure {
    pub(crate) const fn new(consumed: usize, produced: usize, error: ParseError) -> Self {
        Self {
            consumed,
            produced,
            error,
        }
    }

    /// Input bytes committed by the failing call.
    #[must_use]
    pub const fn consumed(self) -> usize {
        self.consumed
    }

    /// Output bytes committed by the failing call.
    #[must_use]
    pub const fn produced(self) -> usize {
        self.produced
    }

    /// Stable bounded terminal parse error.
    #[must_use]
    pub const fn error(self) -> ParseError {
        self.error
    }
}

impl core::fmt::Display for ParseFailure {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            formatter,
            "{} after consuming {} and producing {} bytes in this call",
            self.error, self.consumed, self.produced
        )
    }
}

impl std::error::Error for ParseFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}
