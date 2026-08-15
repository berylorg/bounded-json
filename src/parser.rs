use crate::{
    ContainerKind, ErrorKind, Event, ParseError, ParseFailure, Position, Progress, ScalarKind,
    Step, number::NumberState, string::StringState,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DocumentState {
    Value,
    Trailing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LiteralKind {
    True,
    False,
    Null,
}

impl LiteralKind {
    const fn bytes(self) -> &'static [u8] {
        match self {
            Self::True => b"true",
            Self::False => b"false",
            Self::Null => b"null",
        }
    }

    const fn event(self) -> Event {
        match self {
            Self::True => Event::Boolean(true),
            Self::False => Event::Boolean(false),
            Self::Null => Event::Null,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct LiteralState {
    kind: LiteralKind,
    matched: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TokenState {
    None,
    String {
        state: StringState,
        kind: ScalarKind,
    },
    Number(NumberState),
    Literal(LiteralState),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Terminal {
    Complete,
    Failed(ParseError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Frame {
    Unused,
    Array(ArrayState),
    Object(ObjectState),
}

impl Frame {
    const UNUSED: Self = Self::Unused;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ArrayState {
    FirstValueOrEnd,
    ValueAfterComma,
    CommaOrEnd,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ObjectState {
    FirstNameOrEnd,
    NameAfterComma,
    Colon,
    Value,
    CommaOrEnd,
}

/// Strict incremental JSON parser with caller-selected fixed nesting capacity.
pub struct Parser<const DEPTH: usize = 128> {
    document: DocumentState,
    token: TokenState,
    terminal: Option<Terminal>,
    final_input: bool,
    position: Position,
    frames: [Frame; DEPTH],
    depth: usize,
}

impl<const DEPTH: usize> Default for Parser<DEPTH> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const DEPTH: usize> Parser<DEPTH> {
    /// Constructs a parser at the start of one JSON document.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            document: DocumentState::Value,
            token: TokenState::None,
            terminal: None,
            final_input: false,
            position: Position::START,
            frames: [Frame::UNUSED; DEPTH],
            depth: 0,
        }
    }

    /// Position of the next unconsumed input byte.
    #[must_use]
    pub const fn position(&self) -> Position {
        self.position
    }

    pub(crate) fn consume(
        &mut self,
        byte: u8,
        consumed: usize,
        produced: usize,
    ) -> Result<(), ParseFailure> {
        if self.position.advance(byte) {
            Ok(())
        } else {
            Err(self.failure(ErrorKind::PositionOverflow, consumed, produced))
        }
    }

    pub(crate) fn failure(
        &mut self,
        kind: ErrorKind,
        consumed: usize,
        produced: usize,
    ) -> ParseFailure {
        let error = ParseError::new(kind, self.position);
        self.terminal = Some(Terminal::Failed(error));
        ParseFailure::new(consumed, produced, error)
    }

    pub(crate) const fn event(consumed: usize, produced: usize, event: Event) -> Step {
        Step::new(consumed, produced, Progress::Event(event))
    }

    pub(crate) const fn need_input(consumed: usize) -> Step {
        Step::new(consumed, 0, Progress::NeedInput)
    }

    pub(crate) const fn need_output(consumed: usize) -> Step {
        Step::new(consumed, 0, Progress::NeedOutput)
    }

    /// Advances parsing over one caller-owned input and output window.
    ///
    /// `end_of_input` must remain `true` when the caller resubmits the unconsumed
    /// suffix of a final input window.
    ///
    /// A [`ParseFailure`] reports the exact input and output extents committed by
    /// the failing call. Calling `advance` again returns the same terminal parse
    /// error with zero extents.
    pub fn advance(
        &mut self,
        input: &[u8],
        output: &mut [u8],
        end_of_input: bool,
    ) -> Result<Step, ParseFailure> {
        match self.terminal {
            Some(Terminal::Complete) => {
                return Ok(Step::new(0, 0, Progress::Complete));
            }
            Some(Terminal::Failed(error)) => return Err(ParseFailure::new(0, 0, error)),
            None => {}
        }

        if self.final_input && !end_of_input {
            return Err(self.failure(ErrorKind::InvalidApiUse, 0, 0));
        }
        self.final_input |= end_of_input;

        match self.token {
            TokenState::String { state, kind } => {
                return self.advance_string(state, kind, input, output, end_of_input);
            }
            TokenState::Number(state) => {
                return self.advance_number(state, input, output, end_of_input);
            }
            TokenState::Literal(state) => {
                return self.advance_literal(state, input, end_of_input, 0);
            }
            TokenState::None => {}
        }

        self.advance_structure(input, end_of_input)
    }

    fn advance_structure(
        &mut self,
        input: &[u8],
        end_of_input: bool,
    ) -> Result<Step, ParseFailure> {
        let mut consumed = 0;
        loop {
            while let Some(&byte) = input.get(consumed) {
                if is_whitespace(byte) {
                    self.consume(byte, consumed, 0)?;
                    consumed += 1;
                } else {
                    break;
                }
            }

            if self.depth == 0 && self.document == DocumentState::Trailing {
                return self.finish_trailing(&input[consumed..], end_of_input, consumed);
            }

            let Some(&byte) = input.get(consumed) else {
                return if end_of_input {
                    Err(self.failure(ErrorKind::IncompleteDocument, consumed, 0))
                } else {
                    Ok(Self::need_input(consumed))
                };
            };

            match self.current_frame() {
                None => return self.start_value(byte, input, consumed, end_of_input),
                Some(Frame::Array(ArrayState::FirstValueOrEnd)) => {
                    if byte == b']' {
                        return self.end_container(ContainerKind::Array, byte, consumed);
                    }
                    return self.start_value(byte, input, consumed, end_of_input);
                }
                Some(Frame::Array(ArrayState::ValueAfterComma)) => {
                    return self.start_value(byte, input, consumed, end_of_input);
                }
                Some(Frame::Array(ArrayState::CommaOrEnd)) => match byte {
                    b',' => {
                        self.consume(byte, consumed, 0)?;
                        self.set_current(Frame::Array(ArrayState::ValueAfterComma));
                        consumed += 1;
                    }
                    b']' => return self.end_container(ContainerKind::Array, byte, consumed),
                    _ => return Err(self.failure(ErrorKind::UnexpectedByte, consumed, 0)),
                },
                Some(Frame::Object(ObjectState::FirstNameOrEnd)) => {
                    if byte == b'}' {
                        return self.end_container(ContainerKind::Object, byte, consumed);
                    }
                    return self.start_name(byte, consumed);
                }
                Some(Frame::Object(ObjectState::NameAfterComma)) => {
                    return self.start_name(byte, consumed);
                }
                Some(Frame::Object(ObjectState::Colon)) => {
                    if byte != b':' {
                        return Err(self.failure(ErrorKind::UnexpectedByte, consumed, 0));
                    }
                    self.consume(byte, consumed, 0)?;
                    self.set_current(Frame::Object(ObjectState::Value));
                    consumed += 1;
                }
                Some(Frame::Object(ObjectState::Value)) => {
                    return self.start_value(byte, input, consumed, end_of_input);
                }
                Some(Frame::Object(ObjectState::CommaOrEnd)) => match byte {
                    b',' => {
                        self.consume(byte, consumed, 0)?;
                        self.set_current(Frame::Object(ObjectState::NameAfterComma));
                        consumed += 1;
                    }
                    b'}' => return self.end_container(ContainerKind::Object, byte, consumed),
                    _ => return Err(self.failure(ErrorKind::UnexpectedByte, consumed, 0)),
                },
                Some(Frame::Unused) => unreachable!("unused frame below active depth"),
            }
        }
    }

    fn start_value(
        &mut self,
        byte: u8,
        input: &[u8],
        consumed: usize,
        end_of_input: bool,
    ) -> Result<Step, ParseFailure> {
        match byte {
            b'{' => self.start_container(ContainerKind::Object, byte, consumed),
            b'[' => self.start_container(ContainerKind::Array, byte, consumed),
            b'"' => {
                self.consume(byte, consumed, 0)?;
                self.token = TokenState::String {
                    state: StringState::new(),
                    kind: ScalarKind::String,
                };
                Ok(Self::event(
                    consumed + 1,
                    0,
                    Event::ScalarStart(ScalarKind::String),
                ))
            }
            b'-' | b'0'..=b'9' => {
                self.token = TokenState::Number(NumberState::new());
                Ok(Self::event(
                    consumed,
                    0,
                    Event::ScalarStart(ScalarKind::Number),
                ))
            }
            b't' => self.start_literal(LiteralKind::True, input, consumed, end_of_input),
            b'f' => self.start_literal(LiteralKind::False, input, consumed, end_of_input),
            b'n' => self.start_literal(LiteralKind::Null, input, consumed, end_of_input),
            _ => Err(self.failure(ErrorKind::UnexpectedByte, consumed, 0)),
        }
    }

    fn start_name(&mut self, byte: u8, consumed: usize) -> Result<Step, ParseFailure> {
        if byte != b'"' {
            return Err(self.failure(ErrorKind::UnexpectedByte, consumed, 0));
        }
        self.consume(byte, consumed, 0)?;
        self.token = TokenState::String {
            state: StringState::new(),
            kind: ScalarKind::Name,
        };
        Ok(Self::event(
            consumed + 1,
            0,
            Event::ScalarStart(ScalarKind::Name),
        ))
    }

    fn start_container(
        &mut self,
        kind: ContainerKind,
        byte: u8,
        consumed: usize,
    ) -> Result<Step, ParseFailure> {
        if self.depth == DEPTH {
            return Err(self.failure(ErrorKind::DepthExceeded, consumed, 0));
        }
        self.consume(byte, consumed, 0)?;
        self.frames[self.depth] = match kind {
            ContainerKind::Array => Frame::Array(ArrayState::FirstValueOrEnd),
            ContainerKind::Object => Frame::Object(ObjectState::FirstNameOrEnd),
        };
        self.depth += 1;
        Ok(Self::event(consumed + 1, 0, Event::ContainerStart(kind)))
    }

    fn end_container(
        &mut self,
        kind: ContainerKind,
        byte: u8,
        consumed: usize,
    ) -> Result<Step, ParseFailure> {
        self.consume(byte, consumed, 0)?;
        self.depth -= 1;
        self.frames[self.depth] = Frame::Unused;
        self.finish_value();
        Ok(Self::event(consumed + 1, 0, Event::ContainerEnd(kind)))
    }

    fn current_frame(&self) -> Option<Frame> {
        self.depth.checked_sub(1).map(|index| self.frames[index])
    }

    fn set_current(&mut self, frame: Frame) {
        self.frames[self.depth - 1] = frame;
    }

    fn start_literal(
        &mut self,
        kind: LiteralKind,
        input: &[u8],
        consumed: usize,
        end_of_input: bool,
    ) -> Result<Step, ParseFailure> {
        let state = LiteralState { kind, matched: 0 };
        self.token = TokenState::Literal(state);
        self.advance_literal(state, &input[consumed..], end_of_input, consumed)
    }

    fn advance_literal(
        &mut self,
        mut state: LiteralState,
        input: &[u8],
        end_of_input: bool,
        base_consumed: usize,
    ) -> Result<Step, ParseFailure> {
        let expected = state.kind.bytes();
        let mut consumed = 0;
        while usize::from(state.matched) < expected.len() {
            let Some(&byte) = input.get(consumed) else {
                self.token = TokenState::Literal(state);
                return if end_of_input {
                    Err(self.failure(ErrorKind::IncompleteDocument, base_consumed + consumed, 0))
                } else {
                    Ok(Self::need_input(base_consumed + consumed))
                };
            };
            if byte != expected[usize::from(state.matched)] {
                return Err(self.failure(ErrorKind::UnexpectedByte, base_consumed + consumed, 0));
            }
            self.consume(byte, base_consumed + consumed, 0)?;
            consumed += 1;
            state.matched += 1;
        }

        self.token = TokenState::None;
        self.finish_value();
        Ok(Self::event(base_consumed + consumed, 0, state.kind.event()))
    }

    fn finish_trailing(
        &mut self,
        input: &[u8],
        end_of_input: bool,
        base_consumed: usize,
    ) -> Result<Step, ParseFailure> {
        let mut trailing = 0;
        while let Some(&byte) = input.get(trailing) {
            if !is_whitespace(byte) {
                return Err(self.failure(ErrorKind::TrailingContent, base_consumed + trailing, 0));
            }
            self.consume(byte, base_consumed + trailing, 0)?;
            trailing += 1;
        }

        if end_of_input {
            self.terminal = Some(Terminal::Complete);
            Ok(Step::new(base_consumed + trailing, 0, Progress::Complete))
        } else {
            Ok(Self::need_input(base_consumed + trailing))
        }
    }

    fn finish_value(&mut self) {
        let Some(frame) = self.current_frame() else {
            self.document = DocumentState::Trailing;
            return;
        };
        match frame {
            Frame::Array(ArrayState::FirstValueOrEnd | ArrayState::ValueAfterComma) => {
                self.set_current(Frame::Array(ArrayState::CommaOrEnd));
            }
            Frame::Object(ObjectState::Value) => {
                self.set_current(Frame::Object(ObjectState::CommaOrEnd));
            }
            _ => unreachable!("value completed outside a value position"),
        }
    }

    pub(crate) fn finish_string(&mut self, kind: ScalarKind) {
        self.token = TokenState::None;
        if kind == ScalarKind::Name {
            self.set_current(Frame::Object(ObjectState::Colon));
        } else {
            self.finish_value();
        }
    }

    pub(crate) fn store_string(&mut self, state: StringState, kind: ScalarKind) {
        self.token = TokenState::String { state, kind };
    }

    pub(crate) fn finish_number(&mut self) {
        self.token = TokenState::None;
        self.finish_value();
    }

    pub(crate) fn store_number(&mut self, state: NumberState) {
        self.token = TokenState::Number(state);
    }
}

const fn is_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}
