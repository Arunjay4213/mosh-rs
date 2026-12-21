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

//! Desktop notifications that programs send (mosh-rs, PLAN.md 13.3; upstream
//! ignores all of them): OSC 9, OSC 777 `notify` and OSC 99.

use crate::parseraction::wchar_t;

/// The longest title kept, in bytes of UTF-8.
pub const MAX_TITLE: usize = 128;
/// The longest body kept, in bytes of UTF-8.
pub const MAX_BODY: usize = 512;
/// The longest OSC 99 identifier kept.
const MAX_ID: usize = 64;

/// One notification. The text is untrusted, but always cleaned (`clean`) and
/// bounded; a notification without a title has an empty one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// The title, at most `MAX_TITLE` bytes.
    pub title: String,
    /// The body, at most `MAX_BODY` bytes.
    pub body: String,
}

impl Notification {
    /// A notification with cleaned text, or None if no text is left.
    pub fn new(title: &str, body: &str) -> Option<Notification> {
        let n = Notification {
            title: clean(title, MAX_TITLE),
            body: clean(body, MAX_BODY),
        };
        (!n.title.is_empty() || !n.body.is_empty()).then_some(n)
    }
}

/// `text` without anything a terminal or a screen could act on: tabs and line
/// breaks become spaces; other control characters, line separators and the
/// characters that change the writing direction are dropped. Cut to `max`
/// bytes at a character boundary.
fn clean(text: &str, max: usize) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let c = match c {
            '\t' | '\n' | '\r' => ' ',
            '\u{200e}' | '\u{200f}' | '\u{061c}' => continue,
            '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => continue,
            c if c.is_control() => continue,
            c => c,
        };
        if out.len() + c.len_utf8() > max {
            break;
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// What an OSC string turned out to be.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Parsed {
    /// Not a notification sequence.
    Other,
    /// A notification sequence that shows nothing (yet).
    Nothing,
    /// A finished notification.
    Notification(Notification),
    /// OSC 99 `p=?` with this (safe) identifier: is OSC 99 supported?
    Query(String),
}

/// An OSC 99 notification sent in several sequences (`d=0`), so far.
#[derive(Clone, Debug, Default)]
struct Partial {
    id: String,
    title: Vec<u8>,
    body: Vec<u8>,
}

/// Reads notification sequences. Holds at most one unfinished one.
#[derive(Clone, Debug, Default)]
pub(crate) struct NotificationParser {
    partial: Option<Partial>,
}

impl NotificationParser {
    /// Reads one complete OSC string (without `ESC ]` and its terminator).
    pub(crate) fn parse(&mut self, osc: &[wchar_t]) -> Parsed {
        let is = |prefix: &str| {
            osc.len() >= prefix.len()
                && prefix
                    .bytes()
                    .map(wchar_t::from)
                    .eq(osc[..prefix.len()].iter().copied())
        };
        let text = |from: usize| -> String {
            osc[from..]
                .iter()
                .filter_map(|&c| char::from_u32(c))
                .collect()
        };
        let finished = |title: &str, body: &str| {
            Notification::new(title, body).map_or(Parsed::Nothing, Parsed::Notification)
        };
        if is("9;") {
            let message = text(2);
            // ConEmu's commands: 9;4 is progress, 9;9 the directory.
            let first = message.split(';').next().unwrap_or("");
            if matches!(first.parse::<u8>(), Ok(1..=12)) {
                return Parsed::Nothing;
            }
            finished("", &message)
        } else if is("777;") {
            let rest = text(4);
            let mut parts = rest.splitn(3, ';');
            if parts.next() != Some("notify") {
                return Parsed::Nothing;
            }
            finished(parts.next().unwrap_or(""), parts.next().unwrap_or(""))
        } else if is("99;") {
            self.osc_99(&text(3))
        } else {
            Parsed::Other
        }
    }

    /// OSC 99 after `99;`: `key=value:key=value...;payload`.
    fn osc_99(&mut self, rest: &str) -> Parsed {
        let Some((metadata, payload)) = rest.split_once(';') else {
            return Parsed::Nothing;
        };
        let (mut id, mut done, mut encoded, mut kind) = (String::new(), true, false, "title");
        for pair in metadata.split(':') {
            match pair.trim().split_once('=') {
                Some(("i", v)) => {
                    let safe = |c: &char| c.is_ascii_alphanumeric() || "_-+.".contains(*c);
                    id = v.chars().filter(safe).take(MAX_ID).collect();
                }
                Some(("d", v)) => done = v != "0",
                Some(("e", v)) => encoded = v == "1",
                Some(("p", v)) => kind = v,
                _ => {}
            }
        }
        if kind == "?" {
            return Parsed::Query(id);
        }
        // Another identifier starts another notification.
        let mut partial = match self.partial.take() {
            Some(p) if p.id == id => p,
            _ => Partial {
                id,
                ..Default::default()
            },
        };
        let into = match kind {
            "title" => Some(&mut partial.title),
            "body" => Some(&mut partial.body),
            _ => None, /* an icon, a button, a close request, ... */
        };
        if let Some(into) = into {
            // Cleaning only shortens, so a few times the final size is enough.
            let room = (4 * MAX_BODY).saturating_sub(into.len());
            let bytes = if encoded {
                decode_base64(payload)
            } else {
                payload.as_bytes().to_vec()
            };
            into.extend(bytes.into_iter().take(room));
        }
        if !done {
            self.partial = Some(partial);
            return Parsed::Nothing;
        }
        Notification::new(
            &String::from_utf8_lossy(&partial.title),
            &String::from_utf8_lossy(&partial.body),
        )
        .map_or(Parsed::Nothing, Parsed::Notification)
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Decodes base64 up to the first character that is not part of it (the
/// padding, which is optional).
fn decode_base64(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for b in text.bytes() {
        let Some(v) = BASE64.iter().position(|&x| x == b) else {
            break;
        };
        bits = (bits << 6) | v as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}

/// Encodes base64 with padding.
pub fn encode_base64(data: &[u8]) -> String {
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let bits = (0..3).fold(0u32, |b, i| {
            (b << 8) | u32::from(chunk.get(i).copied().unwrap_or(0))
        });
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(BASE64[(bits >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
