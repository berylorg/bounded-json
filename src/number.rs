use crate::{ErrorKind, Event, ParseFailure, Parser, ScalarKind, Step};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Start,
    Sign,
    Zero,
    Integer,
    FractionDot,
    Fraction,
    ExponentMark,
    ExponentSign,
    ExponentDigits,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct NumberState {
    phase: Phase,
}

impl NumberState {
    pub(crate) const fn new() -> Self {
        Self {
            phase: Phase::Start,
        }
    }

    const fn accepts_end(self) -> bool {
        matches!(
            self.phase,
            Phase::Zero | Phase::Integer | Phase::Fraction | Phase::ExponentDigits
        )
    }
}

impl<const DEPTH: usize> Parser<DEPTH> {
    pub(crate) fn advance_number(
        &mut self,
        mut state: NumberState,
        input: &[u8],
        output: &mut [u8],
        end_of_input: bool,
    ) -> Result<Step, ParseFailure> {
        let mut consumed = 0;
        let mut produced = 0;

        loop {
            let Some(&byte) = input.get(consumed) else {
                self.store_number(state);
                if produced != 0 {
                    return Ok(Self::event(
                        consumed,
                        produced,
                        Event::ScalarFragment(ScalarKind::Number),
                    ));
                }
                if !end_of_input {
                    return Ok(Self::need_input(consumed));
                }
                if state.accepts_end() {
                    self.finish_number();
                    return Ok(Self::event(
                        consumed,
                        0,
                        Event::ScalarEnd(ScalarKind::Number),
                    ));
                }
                return Err(self.failure(ErrorKind::IncompleteDocument, consumed, produced));
            };

            if is_delimiter(byte) && state.accepts_end() {
                self.store_number(state);
                if produced != 0 {
                    return Ok(Self::event(
                        consumed,
                        produced,
                        Event::ScalarFragment(ScalarKind::Number),
                    ));
                }
                self.finish_number();
                return Ok(Self::event(
                    consumed,
                    0,
                    Event::ScalarEnd(ScalarKind::Number),
                ));
            }

            let Some(next) = transition(state.phase, byte) else {
                return Err(self.failure(ErrorKind::InvalidNumber, consumed, produced));
            };

            if produced == output.len() {
                self.store_number(state);
                return if produced == 0 {
                    Ok(Self::need_output(consumed))
                } else {
                    Ok(Self::event(
                        consumed,
                        produced,
                        Event::ScalarFragment(ScalarKind::Number),
                    ))
                };
            }

            self.consume(byte, consumed, produced)?;
            output[produced] = byte;
            consumed += 1;
            produced += 1;
            state.phase = next;
        }
    }
}

const fn transition(phase: Phase, byte: u8) -> Option<Phase> {
    match phase {
        Phase::Start => match byte {
            b'-' => Some(Phase::Sign),
            b'0' => Some(Phase::Zero),
            b'1'..=b'9' => Some(Phase::Integer),
            _ => None,
        },
        Phase::Sign => match byte {
            b'0' => Some(Phase::Zero),
            b'1'..=b'9' => Some(Phase::Integer),
            _ => None,
        },
        Phase::Zero => match byte {
            b'.' => Some(Phase::FractionDot),
            b'e' | b'E' => Some(Phase::ExponentMark),
            _ => None,
        },
        Phase::Integer => match byte {
            b'0'..=b'9' => Some(Phase::Integer),
            b'.' => Some(Phase::FractionDot),
            b'e' | b'E' => Some(Phase::ExponentMark),
            _ => None,
        },
        Phase::FractionDot => match byte {
            b'0'..=b'9' => Some(Phase::Fraction),
            _ => None,
        },
        Phase::Fraction => match byte {
            b'0'..=b'9' => Some(Phase::Fraction),
            b'e' | b'E' => Some(Phase::ExponentMark),
            _ => None,
        },
        Phase::ExponentMark => match byte {
            b'+' | b'-' => Some(Phase::ExponentSign),
            b'0'..=b'9' => Some(Phase::ExponentDigits),
            _ => None,
        },
        Phase::ExponentSign => match byte {
            b'0'..=b'9' => Some(Phase::ExponentDigits),
            _ => None,
        },
        Phase::ExponentDigits => match byte {
            b'0'..=b'9' => Some(Phase::ExponentDigits),
            _ => None,
        },
    }
}

const fn is_delimiter(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b',' | b']' | b'}')
}
