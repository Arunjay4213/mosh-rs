// Mosh: the mobile shell
// Copyright 2012 Keith Winstein
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <http://www.gnu.org/licenses/>.
//
// In addition, as a special exception, the copyright holders give
// permission to link the code of portions of this program with the
// OpenSSL library under certain conditions as described in each
// individual source file, and distribute linked combinations including
// the two.
//
// You must obey the GNU General Public License in all respects for all
// of the code used other than OpenSSL. If you modify file(s) with this
// exception, you may extend this exception to your version of the
// file(s), but you are not obligated to do so. If you do not wish to do
// so, delete this exception statement from your version. If you delete
// this exception statement from all source files in the program, then
// also delete it here.
// Ported from: (new; mosh-rs extension, no upstream equivalent)

//! The client's side of the keyboard protocols and colour queries (mosh-rs,
//! PLAN.md 13.3): asking the host terminal what it can do, setting the
//! keyboard mode the remote program wants, and reading keys in the encodings
//! that follow from it. With `--keyboard=off`, or while nothing was asked or
//! set, input passes through byte by byte as in upstream.

use mosh_network::timestamp;
use mosh_terminal::keyboard::ALL_KITTY_FLAGS;
use mosh_terminal::{HostColors, KeyboardMode, Rgb};

/// How long the client waits at startup for the host terminal's answers (ms).
/// Every terminal answers the last question, so only something that is no
/// terminal takes this long.
pub const ANSWER_TIMEOUT: u64 = 250;
/// How long an unfinished key sequence at the end of a read is held (ms).
const HOLD_TIMEOUT: u64 = 50;
/// How long after leaving the kitty protocol keys typed before may still
/// arrive in its encoding (ms).
const LATE_KEYS: u64 = 1000;
/// The longest sequence recognised; a longer one passes as plain bytes.
const MAX_SEQUENCE: usize = 256;

/// The first questions: colours, kitty keyboard flags, and device attributes,
/// which every terminal answers, so their answer ends the round.
const ASK: &[u8] = b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\\x1b[?u\x1b[c";
/// The second round, for a terminal with the kitty protocol: the flags left
/// after setting all of them are the ones it has.
const ASK_FLAGS: &[u8] = b"\x1b[>31u\x1b[?u\x1b[<u\x1b[c";

/// Where the questions to the host terminal stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Asking {
    /// Nothing was asked.
    #[default]
    NotAsked,
    /// `ASK` was sent; whether the kitty question was answered so far.
    Support { kitty: bool },
    /// `ASK_FLAGS` was sent.
    Flags,
    /// All answers are in.
    Answered,
}

/// What became of a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    /// Pressed or repeated.
    Press,
    /// Released.
    Release,
    /// Shift, Ctrl and the like by themselves.
    Modifier,
}

/// A key that arrived as one escape sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// What to send to the server.
    pub bytes: Vec<u8>,
    /// The byte the old encoding would have sent, if it is a single one.
    pub plain: Option<u8>,
    /// Press, release or modifier.
    pub kind: KeyKind,
    /// What the prediction engine should see.
    pub predict: Vec<u8>,
}

/// One piece of user input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// A byte, to be handled as upstream does.
    Byte(u8),
    /// A key in one of the new encodings.
    Key(Key),
}

/// An answer from the host terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Color(u8, Rgb),
    KittyFlags(u8),
    DeviceAttributes,
}

/// What one escape sequence was.
enum Sequence {
    /// It is not complete yet.
    Unfinished,
    /// It means nothing here: its bytes pass one by one.
    Plain,
    /// `usize` bytes long.
    Key(usize, Key),
    /// `usize` bytes long. None: an answer that says nothing.
    Answer(usize, Option<Answer>),
}

/// See the module text. The default: nothing asked, nothing set.
#[derive(Default)]
pub struct HostKeys {
    asking: Asking,
    kitty_flags: u8,
    colors: HostColors,
    /// The mode the host terminal's current screen is in because of us. One
    /// entry is on its kitty stack exactly while `kitty_flags` is not 0.
    mode: KeyboardMode,
    /// Until when keys may arrive in kitty's encoding after it was left.
    late_until: u64,
    /// The mode was set at least once, so such keys can arrive.
    used: bool,
    /// An unfinished sequence, and since when.
    held: Vec<u8>,
    held_since: u64,
}

impl HostKeys {
    /// Starts asking; the bytes are for the host terminal.
    pub fn ask(&mut self) -> &'static [u8] {
        self.asking = Asking::Support { kitty: false };
        ASK
    }

    /// Whether answers are still due.
    pub fn waiting(&self) -> bool {
        matches!(self.asking, Asking::Support { .. } | Asking::Flags)
    }

    /// The kitty keyboard flags the host terminal has, as far as known.
    pub fn kitty_flags(&self) -> u8 {
        self.kitty_flags
    }

    /// The host terminal's default colours, as far as known.
    pub fn colors(&self) -> HostColors {
        self.colors
    }

    /// Takes an answer in; returns the next question, if any.
    fn answer(&mut self, a: Answer) -> &'static [u8] {
        match (self.asking, a) {
            (_, Answer::Color(10, c)) => self.colors.fg = Some(c),
            (_, Answer::Color(_, c)) => self.colors.bg = Some(c),
            (Asking::Support { .. }, Answer::KittyFlags(_)) => {
                self.asking = Asking::Support { kitty: true };
            }
            (Asking::Support { kitty: true }, Answer::DeviceAttributes) => {
                self.asking = Asking::Flags;
                return ASK_FLAGS;
            }
            (Asking::Flags, Answer::KittyFlags(flags)) => self.kitty_flags = flags,
            (Asking::Support { kitty: false } | Asking::Flags, Answer::DeviceAttributes) => {
                self.asking = Asking::Answered;
            }
            (Asking::NotAsked | Asking::Answered, _) => {}
        }
        b""
    }

    /// The bytes that bring the host terminal into `wanted`.
    pub fn set_mode(&mut self, wanted: KeyboardMode) -> Vec<u8> {
        // Exactly the flags the program asked for: one more changes how some
        // terminals send other keys too (PLAN.md 13.3).
        let flags = wanted.kitty_flags & self.kitty_flags;
        let new = KeyboardMode {
            kitty_flags: flags,
            ..wanted
        };
        let mut out = String::new();
        match (self.mode.kitty_flags, flags) {
            (old, new) if old == new => {}
            (0, new) => out.push_str(&format!("\x1b[>{new}u")),
            (_, 0) => {
                out.push_str("\x1b[<u");
                self.late_until = timestamp() + LATE_KEYS;
            }
            (_, new) => out.push_str(&format!("\x1b[={new};1u")),
        }
        if new.modify_other_keys != self.mode.modify_other_keys {
            match new.modify_other_keys {
                0 => out.push_str("\x1b[>4m"),
                level => out.push_str(&format!("\x1b[>4;{level}m")),
            }
        }
        self.mode = new;
        self.used |= new != KeyboardMode::default();
        out.into_bytes()
    }

    /// The bytes that undo the mode, without noting it: for the panic hook.
    pub fn off_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.mode.kitty_flags != 0 {
            out.extend_from_slice(b"\x1b[<u");
        }
        if self.mode.modify_other_keys != 0 {
            out.extend_from_slice(b"\x1b[>4m");
        }
        out
    }

    /// Back to the host terminal's own keyboard mode: before its screen is
    /// switched or handed back, and while the escape key waits for the next.
    pub fn off(&mut self) -> Vec<u8> {
        self.set_mode(KeyboardMode::default())
    }

    /// Milliseconds until `flush` has something to do (`i32::MAX`: nothing).
    pub fn wait_time(&self) -> i32 {
        if self.held.is_empty() {
            return i32::MAX;
        }
        let due = self.held_since + HOLD_TIMEOUT;
        i32::try_from(due.saturating_sub(timestamp())).unwrap_or(i32::MAX)
    }

    /// The bytes of an unfinished sequence that was held long enough: a key
    /// such as Alt-[ after all.
    pub fn flush(&mut self) -> Vec<Input> {
        if self.held.is_empty() || self.wait_time() > 0 {
            return Vec::new();
        }
        self.held.drain(..).map(Input::Byte).collect()
    }

    /// Splits what the host terminal sent into input for the session and
    /// answers to our questions. The bytes returned are the next question.
    pub fn scan(&mut self, read: &[u8]) -> (Vec<Input>, &'static [u8]) {
        if !self.used && !self.waiting() && self.held.is_empty() {
            return (read.iter().copied().map(Input::Byte).collect(), b"");
        }
        let mut data = std::mem::take(&mut self.held);
        data.extend_from_slice(read);
        let mut out = Vec::new();
        let mut question: &'static [u8] = b"";
        let mut i = 0;
        while i < data.len() {
            if data[i] != 0x1b {
                out.push(Input::Byte(data[i]));
                i += 1;
                continue;
            }
            match self.sequence(&data[i..]) {
                Sequence::Plain => {
                    out.push(Input::Byte(data[i]));
                    i += 1;
                }
                Sequence::Key(len, key) => {
                    out.push(Input::Key(key));
                    i += len;
                }
                Sequence::Answer(len, answer) => {
                    if let Some(a) = answer {
                        let next = self.answer(a);
                        if !next.is_empty() {
                            question = next;
                        }
                    }
                    i += len;
                }
                Sequence::Unfinished => {
                    self.held = data.split_off(i);
                    self.held_since = timestamp();
                    break;
                }
            }
        }
        (out, question)
    }

    /// Reads the sequence that starts `s` (an ESC).
    fn sequence(&self, s: &[u8]) -> Sequence {
        let unfinished = if s.len() < MAX_SEQUENCE {
            Sequence::Unfinished
        } else {
            Sequence::Plain
        };
        match s.get(1) {
            // The Esc key is not held, unless an answer may start here or the
            // kitty protocol is on, in which the key does not arrive as ESC.
            None if self.waiting()
                || self.mode.kitty_flags != 0
                || timestamp() < self.late_until =>
            {
                unfinished
            }
            Some(b'[') => {
                let params = s[2..].iter().take_while(|b| (0x20..=0x3f).contains(*b));
                let end = 2 + params.count();
                match s.get(end) {
                    None => unfinished,
                    Some(&last @ 0x40..=0x7e) if end < MAX_SEQUENCE => {
                        self.csi(&s[..=end], &s[2..end], last)
                    }
                    Some(_) => Sequence::Plain,
                }
            }
            Some(b']') if self.asking != Asking::NotAsked && self.is_color_answer(s) => {
                let text = s[2..].iter().take_while(|b| (0x20..=0x7e).contains(*b));
                let end = 2 + text.count();
                let len = match (s.get(end), s.get(end + 1)) {
                    (Some(0x07), _) => end + 1,
                    (Some(0x1b), Some(b'\\')) => end + 2,
                    (None, _) | (Some(0x1b), None) => return unfinished,
                    _ => return Sequence::Plain,
                };
                Sequence::Answer(len, color_answer(&s[2..end]))
            }
            _ => Sequence::Plain,
        }
    }

    /// Whether `s` is, or may still become, `ESC ] 10 ;` or `ESC ] 11 ;`.
    fn is_color_answer(&self, s: &[u8]) -> bool {
        [b"\x1b]10;", b"\x1b]11;"]
            .iter()
            .any(|start| s.iter().zip(start.iter()).all(|(a, b)| a == b))
    }

    /// Reads the CSI sequence `whole` with parameters `params` and final byte
    /// `last`.
    fn csi(&self, whole: &[u8], params: &[u8], last: u8) -> Sequence {
        let len = whole.len();
        if let (Some(b'?'), b'u' | b'c') = (params.first(), last) {
            let answer = if last == b'c' {
                Some(Answer::DeviceAttributes)
            } else {
                number(&params[1..])
                    .map(|flags| Answer::KittyFlags((flags & u32::from(ALL_KITTY_FLAGS)) as u8))
            };
            return Sequence::Answer(len, answer);
        }
        let fields: Vec<&[u8]> = params.split(|&b| b == b';').collect();
        let field = |n: usize, sub: usize| -> Option<u32> {
            number(fields.get(n)?.split(|&b| b == b':').nth(sub)?)
        };
        match last {
            b'u' => {
                let Some(code) = field(0, 0) else {
                    return Sequence::Plain;
                };
                let key = Pressed {
                    code,
                    shifted: field(0, 1),
                    base: field(0, 2),
                    text: field(2, 0),
                    modifiers: field(1, 0).unwrap_or(1).saturating_sub(1),
                };
                let kind = if is_modifier(code) {
                    KeyKind::Modifier
                } else {
                    kind(field(1, 1))
                };
                Sequence::Key(len, key.into_key(whole.to_vec(), kind))
            }
            // modifyOtherKeys: CSI 27 ; modifiers ; code ~
            b'~' if fields.len() == 3 && field(0, 0) == Some(27) => {
                let (Some(modifiers), Some(code)) = (field(1, 0), field(2, 0)) else {
                    return Sequence::Plain;
                };
                let key = Pressed {
                    code,
                    // xterm reports the character the key produces with Shift.
                    shifted: Some(code),
                    base: None,
                    text: None,
                    modifiers: modifiers.saturating_sub(1),
                };
                Sequence::Key(len, key.into_key(whole.to_vec(), KeyKind::Press))
            }
            // A function or cursor key that carries an event type.
            b'~' | b'A'..=b'S' if field(1, 1).is_some() => {
                let kind = kind(field(1, 1));
                Sequence::Key(
                    len,
                    Key {
                        bytes: whole.to_vec(),
                        plain: None,
                        kind,
                        predict: match kind {
                            KeyKind::Press => vec![0x1b, b'[', last],
                            _ => Vec::new(),
                        },
                    },
                )
            }
            _ => Sequence::Plain,
        }
    }
}

/// The event type's meaning: 1 press, 2 repeat, 3 release.
fn kind(event: Option<u32>) -> KeyKind {
    match event {
        Some(3) => KeyKind::Release,
        _ => KeyKind::Press,
    }
}

/// Kitty's codes for lock and modifier keys.
fn is_modifier(code: u32) -> bool {
    (57358..=57360).contains(&code) || (57441..=57454).contains(&code)
}

/// A key as the new encodings describe it.
struct Pressed {
    code: u32,
    shifted: Option<u32>,
    base: Option<u32>,
    text: Option<u32>,
    /// Shift 1, Alt 2, Ctrl 4, others above; Caps Lock 64 and Num Lock 128.
    modifiers: u32,
}

impl Pressed {
    const SHIFT: u32 = 1;
    const CTRL: u32 = 4;
    const CAPS_LOCK: u32 = 64;
    const LOCKS: u32 = Self::CAPS_LOCK | 128;

    fn into_key(self, bytes: Vec<u8>, kind: KeyKind) -> Key {
        let plain = if kind == KeyKind::Modifier {
            None
        } else {
            self.plain()
        };
        let modifiers = self.modifiers & !Self::LOCKS;
        let predict = match (kind, plain) {
            (KeyKind::Release | KeyKind::Modifier, _) => Vec::new(),
            // Text, or an unmodified Enter, Tab, Esc or Backspace.
            (_, Some(b))
                if modifiers == 0 || (modifiers == Self::SHIFT && (0x20..0x7f).contains(&b)) =>
            {
                vec![b]
            }
            _ => bytes.clone(),
        };
        Key {
            bytes,
            plain,
            kind,
            predict,
        }
    }

    /// The single byte the old encoding sends for this key.
    fn plain(&self) -> Option<u8> {
        let ascii = |c: u32| u8::try_from(c).ok().filter(u8::is_ascii);
        let shift = self.modifiers & Self::SHIFT != 0;
        match self.modifiers & !(Self::LOCKS | Self::SHIFT) {
            0 => {}
            Self::CTRL => {
                // What the key is with Shift, then without; for a key of
                // another alphabet, what it is on a US keyboard.
                let shifted = self.shifted.filter(|_| shift);
                let base = self.base.filter(|_| self.code >= 0x80);
                return [shifted, Some(self.code), base]
                    .into_iter()
                    .flatten()
                    .filter_map(ascii)
                    .find_map(control);
            }
            _ => return None,
        }
        if let Some(text) = self.text {
            return ascii(text);
        }
        let caps_lock = self.modifiers & Self::CAPS_LOCK != 0;
        match self.code {
            97..=122 if shift != caps_lock => Some((self.code as u8).to_ascii_uppercase()),
            57399..=57408 => Some(b'0' + (self.code - 57399) as u8), /* keypad */
            57409 => Some(b'.'),
            57414 => Some(b'\r'),
            97..=122 => ascii(self.code),
            0x20..=0x7e if shift => self.shifted.and_then(ascii),
            code => ascii(code),
        }
    }
}

/// The control character for Ctrl and this character, as terminals send it.
fn control(c: u8) -> Option<u8> {
    Some(match c {
        b'@' | b' ' | b'2' => 0x00,
        b'a'..=b'z' => c - b'a' + 1,
        b'A'..=b'Z' => c - b'A' + 1,
        b'[' | b'3' => 0x1b,
        b'\\' | b'4' => 0x1c,
        b']' | b'5' => 0x1d,
        b'^' | b'6' | b'~' => 0x1e,
        b'_' | b'7' | b'/' => 0x1f,
        b'?' | b'8' => 0x7f,
        _ => return None,
    })
}

/// A decimal number of at most 7 digits.
fn number(s: &[u8]) -> Option<u32> {
    if s.is_empty() || s.len() > 7 || !s.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(s.iter().fold(0, |n, d| n * 10 + u32::from(d - b'0')))
}

/// `10;rgb:RRRR/GGGG/BBBB` or 11, with 1 to 4 hex digits for each part (or
/// `rgba:`, whose last part is ignored).
fn color_answer(s: &[u8]) -> Option<Answer> {
    let s = std::str::from_utf8(s).ok()?;
    let (which, color) = s.split_once(';')?;
    let which = which.parse().ok()?;
    let parts = color
        .strip_prefix("rgb:")
        .or_else(|| color.strip_prefix("rgba:"))?;
    let mut parts = parts.split('/').map(|p| {
        let ok = (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_hexdigit());
        let v = u32::from_str_radix(p, 16).ok().filter(|_| ok)?;
        // Scaled to 16 bits: f is ffff, 80 is 8080.
        let max = (1u32 << (4 * p.len())) - 1;
        u16::try_from(v * 0xffff / max).ok()
    });
    let mut next = || parts.next().flatten();
    Some(Answer::Color(which, [next()?, next()?, next()?]))
}
