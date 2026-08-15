use crate::{ErrorKind, Event, ParseFailure, Parser, ScalarKind, Step};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Normal,
    Escape,
    Unicode {
        value: u16,
        digits: u8,
    },
    HighBackslash {
        high: u16,
    },
    HighU {
        high: u16,
    },
    LowUnicode {
        high: u16,
        value: u16,
        digits: u8,
    },
    Utf8 {
        bytes: [u8; 4],
        len: u8,
        expected: u8,
    },
    Pending {
        bytes: [u8; 4],
        len: u8,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct StringState {
    phase: Phase,
}

impl StringState {
    pub(crate) const fn new() -> Self {
        Self {
            phase: Phase::Normal,
        }
    }
}

impl<const DEPTH: usize> Parser<DEPTH> {
    pub(crate) fn advance_string(
        &mut self,
        mut state: StringState,
        kind: ScalarKind,
        input: &[u8],
        output: &mut [u8],
        end_of_input: bool,
    ) -> Result<Step, ParseFailure> {
        let mut consumed = 0;
        let mut produced = 0;

        loop {
            if let Phase::Pending { bytes, len } = state.phase {
                let len = usize::from(len);
                if output.len().saturating_sub(produced) < len {
                    self.store_string(state, kind);
                    return if produced == 0 {
                        Ok(Self::need_output(consumed))
                    } else {
                        Ok(string_fragment(consumed, produced, kind))
                    };
                }
                output[produced..produced + len].copy_from_slice(&bytes[..len]);
                produced += len;
                state.phase = Phase::Normal;
                continue;
            }

            if let Phase::Utf8 {
                mut bytes,
                mut len,
                expected,
            } = state.phase
            {
                while len < expected {
                    let Some(&byte) = input.get(consumed) else {
                        state.phase = Phase::Utf8 {
                            bytes,
                            len,
                            expected,
                        };
                        return self.string_input_exhausted(
                            state,
                            kind,
                            consumed,
                            produced,
                            end_of_input,
                        );
                    };
                    if !valid_continuation(bytes[0], len, expected, byte) {
                        return Err(self.failure(ErrorKind::InvalidUtf8, consumed, produced));
                    }
                    self.consume(byte, consumed, produced)?;
                    bytes[usize::from(len)] = byte;
                    len += 1;
                    consumed += 1;
                }
                state.phase = Phase::Pending {
                    bytes,
                    len: expected,
                };
                continue;
            }

            match state.phase {
                Phase::Normal => {
                    let Some(&byte) = input.get(consumed) else {
                        return self.string_input_exhausted(
                            state,
                            kind,
                            consumed,
                            produced,
                            end_of_input,
                        );
                    };
                    match byte {
                        b'"' => {
                            if produced != 0 {
                                self.store_string(state, kind);
                                return Ok(string_fragment(consumed, produced, kind));
                            }
                            self.consume(byte, consumed, produced)?;
                            self.finish_string(kind);
                            return Ok(Self::event(consumed + 1, 0, Event::ScalarEnd(kind)));
                        }
                        b'\\' => {
                            if produced != 0 {
                                self.store_string(state, kind);
                                return Ok(string_fragment(consumed, produced, kind));
                            }
                            self.consume(byte, consumed, produced)?;
                            consumed += 1;
                            state.phase = Phase::Escape;
                        }
                        0x00..=0x1f => {
                            return Err(self.failure(
                                ErrorKind::UnexpectedByte,
                                consumed,
                                produced,
                            ));
                        }
                        0x20..=0x7f => {
                            if produced == output.len() {
                                self.store_string(state, kind);
                                return if produced == 0 {
                                    Ok(Self::need_output(consumed))
                                } else {
                                    Ok(string_fragment(consumed, produced, kind))
                                };
                            }
                            self.consume(byte, consumed, produced)?;
                            output[produced] = byte;
                            consumed += 1;
                            produced += 1;
                        }
                        _ => {
                            let Some(expected) = utf8_len(byte) else {
                                return Err(self.failure(
                                    ErrorKind::InvalidUtf8,
                                    consumed,
                                    produced,
                                ));
                            };
                            if output.len().saturating_sub(produced) < usize::from(expected) {
                                self.store_string(state, kind);
                                return if produced == 0 {
                                    Ok(Self::need_output(consumed))
                                } else {
                                    Ok(string_fragment(consumed, produced, kind))
                                };
                            }
                            let mut bytes = [0; 4];
                            bytes[0] = byte;
                            self.consume(byte, consumed, produced)?;
                            consumed += 1;
                            state.phase = Phase::Utf8 {
                                bytes,
                                len: 1,
                                expected,
                            };
                        }
                    }
                }
                Phase::Escape => {
                    let Some(&byte) = input.get(consumed) else {
                        return self.string_input_exhausted(
                            state,
                            kind,
                            consumed,
                            produced,
                            end_of_input,
                        );
                    };
                    let decoded = match byte {
                        b'"' | b'\\' | b'/' => Some(byte),
                        b'b' => Some(0x08),
                        b'f' => Some(0x0c),
                        b'n' => Some(b'\n'),
                        b'r' => Some(b'\r'),
                        b't' => Some(b'\t'),
                        b'u' => None,
                        _ => {
                            return Err(self.failure(ErrorKind::InvalidEscape, consumed, produced));
                        }
                    };
                    self.consume(byte, consumed, produced)?;
                    consumed += 1;
                    state.phase = if let Some(decoded) = decoded {
                        Phase::Pending {
                            bytes: [decoded, 0, 0, 0],
                            len: 1,
                        }
                    } else {
                        Phase::Unicode {
                            value: 0,
                            digits: 0,
                        }
                    };
                }
                Phase::Unicode { value, digits } => {
                    let Some(&byte) = input.get(consumed) else {
                        return self.string_input_exhausted(
                            state,
                            kind,
                            consumed,
                            produced,
                            end_of_input,
                        );
                    };
                    let Some(digit) = hex(byte) else {
                        return Err(self.failure(ErrorKind::InvalidEscape, consumed, produced));
                    };
                    self.consume(byte, consumed, produced)?;
                    consumed += 1;
                    let value = (value << 4) | u16::from(digit);
                    let digits = digits + 1;
                    state.phase = if digits != 4 {
                        Phase::Unicode { value, digits }
                    } else if (0xd800..=0xdbff).contains(&value) {
                        Phase::HighBackslash { high: value }
                    } else if (0xdc00..=0xdfff).contains(&value) {
                        return Err(self.failure(ErrorKind::UnpairedSurrogate, consumed, produced));
                    } else {
                        let (bytes, len) = encode_scalar(u32::from(value));
                        Phase::Pending { bytes, len }
                    };
                }
                Phase::HighBackslash { high } => {
                    let Some(&byte) = input.get(consumed) else {
                        return self.string_input_exhausted(
                            state,
                            kind,
                            consumed,
                            produced,
                            end_of_input,
                        );
                    };
                    if byte != b'\\' {
                        return Err(self.failure(ErrorKind::UnpairedSurrogate, consumed, produced));
                    }
                    self.consume(byte, consumed, produced)?;
                    consumed += 1;
                    state.phase = Phase::HighU { high };
                }
                Phase::HighU { high } => {
                    let Some(&byte) = input.get(consumed) else {
                        return self.string_input_exhausted(
                            state,
                            kind,
                            consumed,
                            produced,
                            end_of_input,
                        );
                    };
                    if byte != b'u' {
                        return Err(self.failure(ErrorKind::UnpairedSurrogate, consumed, produced));
                    }
                    self.consume(byte, consumed, produced)?;
                    consumed += 1;
                    state.phase = Phase::LowUnicode {
                        high,
                        value: 0,
                        digits: 0,
                    };
                }
                Phase::LowUnicode {
                    high,
                    value,
                    digits,
                } => {
                    let Some(&byte) = input.get(consumed) else {
                        return self.string_input_exhausted(
                            state,
                            kind,
                            consumed,
                            produced,
                            end_of_input,
                        );
                    };
                    let Some(digit) = hex(byte) else {
                        return Err(self.failure(ErrorKind::InvalidEscape, consumed, produced));
                    };
                    self.consume(byte, consumed, produced)?;
                    consumed += 1;
                    let value = (value << 4) | u16::from(digit);
                    let digits = digits + 1;
                    if digits != 4 {
                        state.phase = Phase::LowUnicode {
                            high,
                            value,
                            digits,
                        };
                    } else if !(0xdc00..=0xdfff).contains(&value) {
                        return Err(self.failure(ErrorKind::UnpairedSurrogate, consumed, produced));
                    } else {
                        let scalar = 0x1_0000
                            + ((u32::from(high) - 0xd800) << 10)
                            + (u32::from(value) - 0xdc00);
                        let (bytes, len) = encode_scalar(scalar);
                        state.phase = Phase::Pending { bytes, len };
                    }
                }
                Phase::Utf8 { .. } | Phase::Pending { .. } => {
                    return Err(self.failure(ErrorKind::UnexpectedByte, consumed, produced));
                }
            }
        }
    }

    fn string_input_exhausted(
        &mut self,
        state: StringState,
        kind: ScalarKind,
        consumed: usize,
        produced: usize,
        end_of_input: bool,
    ) -> Result<Step, ParseFailure> {
        self.store_string(state, kind);
        if produced != 0 {
            return Ok(string_fragment(consumed, produced, kind));
        }
        if !end_of_input {
            return Ok(Self::need_input(consumed));
        }
        let kind = match state.phase {
            Phase::HighBackslash { .. } | Phase::HighU { .. } | Phase::LowUnicode { .. } => {
                ErrorKind::UnpairedSurrogate
            }
            _ => ErrorKind::IncompleteDocument,
        };
        Err(self.failure(kind, consumed, produced))
    }
}

const fn string_fragment(consumed: usize, produced: usize, kind: ScalarKind) -> Step {
    Parser::<0>::event(consumed, produced, Event::ScalarFragment(kind))
}

const fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

const fn utf8_len(first: u8) -> Option<u8> {
    match first {
        0xc2..=0xdf => Some(2),
        0xe0..=0xef => Some(3),
        0xf0..=0xf4 => Some(4),
        _ => None,
    }
}

const fn valid_continuation(first: u8, index: u8, expected: u8, byte: u8) -> bool {
    if byte < 0x80 || byte > 0xbf {
        return false;
    }
    if index != 1 {
        return true;
    }
    match (first, expected) {
        (0xe0, 3) => byte >= 0xa0,
        (0xed, 3) => byte <= 0x9f,
        (0xf0, 4) => byte >= 0x90,
        (0xf4, 4) => byte <= 0x8f,
        _ => true,
    }
}

const fn encode_scalar(value: u32) -> ([u8; 4], u8) {
    let mut bytes = [0; 4];
    if value <= 0x7f {
        bytes[0] = value as u8;
        (bytes, 1)
    } else if value <= 0x7ff {
        bytes[0] = 0xc0 | ((value >> 6) as u8);
        bytes[1] = 0x80 | ((value & 0x3f) as u8);
        (bytes, 2)
    } else if value <= 0xffff {
        bytes[0] = 0xe0 | ((value >> 12) as u8);
        bytes[1] = 0x80 | (((value >> 6) & 0x3f) as u8);
        bytes[2] = 0x80 | ((value & 0x3f) as u8);
        (bytes, 3)
    } else {
        bytes[0] = 0xf0 | ((value >> 18) as u8);
        bytes[1] = 0x80 | (((value >> 12) & 0x3f) as u8);
        bytes[2] = 0x80 | (((value >> 6) & 0x3f) as u8);
        bytes[3] = 0x80 | ((value & 0x3f) as u8);
        (bytes, 4)
    }
}
