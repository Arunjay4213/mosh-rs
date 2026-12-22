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

//! The emulator's part of the mosh-rs v0.2 extensions (PLAN.md 13.3):
//! notifications, keyboard modes, text styles and colour queries. `Extensions`
//! is part of the framebuffer but not of its equality: what must reach the
//! client is compared in `Complete`, only when the client asked for it. All of
//! it is off until the owner turns it on, and then upstream's output is not
//! changed by any of these sequences.

use crate::keyboard::{KeyboardMode, KeyboardState};
use crate::notification::{Notification, NotificationParser, Parsed};
use crate::parseraction::wchar_t;
use crate::terminaldispatcher::Dispatcher;
use crate::terminalframebuffer::Framebuffer;

/// A colour: red, green, blue.
pub type Rgb = [u16; 3];

/// The host terminal's default colours, where known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostColors {
    /// Foreground (OSC 10).
    pub fg: Option<Rgb>,
    /// Background (OSC 11).
    pub bg: Option<Rgb>,
}

/// The state of the extensions in one emulator.
#[derive(Clone, Debug, Default)]
pub struct Extensions {
    /// Finished notifications for the owner to take; None: not collected.
    notifications: Option<Vec<Notification>>,
    parser: NotificationParser,
    /// The user's terminal gets the notifications. Without it, a query for
    /// OSC 99 support stays unanswered, as in upstream.
    pub notifications_shown: bool,
    pub(crate) keyboard: KeyboardState,
    /// The kitty keyboard flags the user's terminal has; 0: the protocol is
    /// not supported and `CSI ? u` stays unanswered.
    pub supported_kitty_flags: u8,
    /// Whether dim, strikethrough and underline styles are recorded.
    pub text_styles: bool,
    /// The answers to OSC 10 and OSC 11 queries.
    pub colors: HostColors,
}

impl Extensions {
    /// Collect notifications from now on.
    pub fn collect_notifications(&mut self) {
        self.notifications.get_or_insert_with(Vec::new);
    }

    /// The notifications finished since the last call, oldest first.
    pub fn take_notifications(&mut self) -> Vec<Notification> {
        self.notifications
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Handles the OSC strings that belong to the extensions, all of which
    /// upstream ignores; false if `osc` is another one.
    pub(crate) fn osc(&mut self, osc: &[wchar_t], to_host: &mut Vec<u8>) -> bool {
        match self.parser.parse(osc) {
            Parsed::Other => return self.color_query(osc, to_host),
            Parsed::Nothing => {}
            Parsed::Notification(n) => {
                if let Some(notifications) = &mut self.notifications {
                    notifications.push(n);
                }
            }
            Parsed::Query(id) => {
                if self.notifications_shown {
                    to_host.extend(format!("\x1b]99;i={id}:p=?;p=title,body\x1b\\").bytes());
                }
            }
        }
        true
    }

    /// `OSC 10 ; ?` and `OSC 11 ; ?`. More `?`s ask for the next colours, as
    /// in xterm. Setting a colour stays ignored, as upstream.
    fn color_query(&self, osc: &[wchar_t], to_host: &mut Vec<u8>) -> bool {
        let text: String = osc
            .iter()
            .take(16)
            .filter_map(|&c| char::from_u32(c))
            .collect();
        let mut fields = text.split(';');
        let first = match fields.next() {
            Some("10") => 10,
            Some("11") => 11,
            _ => return false,
        };
        for (number, field) in (first..).zip(fields) {
            let color = match number {
                10 => self.colors.fg,
                11 => self.colors.bg,
                _ => None,
            };
            if let (Some([r, g, b]), "?") = (color, field) {
                to_host.extend(format!("\x1b]{number};rgb:{r:04x}/{g:04x}/{b:04x}\x1b\\").bytes());
            }
        }
        true
    }

    /// The keyboard mode the program asked for, as far as the user's terminal
    /// has it.
    pub fn keyboard_mode(&self, alternate_screen: bool) -> KeyboardMode {
        let mut mode = self.keyboard.mode(alternate_screen);
        mode.kitty_flags &= self.supported_kitty_flags;
        mode
    }
}

/// `CSI > flags u`: push.
pub(crate) fn kitty_push(fb: &mut Framebuffer, dispatch: &mut Dispatcher) {
    let flags = dispatch.getparam(0, 0);
    fb.ext.keyboard.push(fb.ds.alternate_screen, flags);
}

/// `CSI < count u`: pop.
pub(crate) fn kitty_pop(fb: &mut Framebuffer, dispatch: &mut Dispatcher) {
    let count = dispatch.getparam(0, 1);
    fb.ext.keyboard.pop(fb.ds.alternate_screen, count);
}

/// `CSI = flags ; how u`: change the current flags.
pub(crate) fn kitty_set(fb: &mut Framebuffer, dispatch: &mut Dispatcher) {
    let (flags, how) = (dispatch.getparam(0, 0), dispatch.getparam(1, 1));
    fb.ext.keyboard.set(fb.ds.alternate_screen, flags, how);
}

/// `CSI ? u`: which flags are set? Answered only if the user's terminal has
/// the protocol, because the answer is how programs detect it.
pub(crate) fn kitty_query(fb: &mut Framebuffer, dispatch: &mut Dispatcher) {
    if fb.ext.supported_kitty_flags != 0 {
        let flags = fb.ext.keyboard_mode(fb.ds.alternate_screen).kitty_flags;
        dispatch
            .terminal_to_host
            .extend(format!("\x1b[?{flags}u").bytes());
    }
}

/// `CSI > 4 ; level m` sets modifyOtherKeys; without a level, and for
/// `CSI > m`, it is reset.
pub(crate) fn modify_other_keys(fb: &mut Framebuffer, dispatch: &mut Dispatcher) {
    if matches!(dispatch.getparam(0, 0), 0 | 4) {
        let level = dispatch.getparam(1, 0);
        fb.ext.keyboard.set_modify_other_keys(level);
    }
}

/// `CSI > 4 n` turns modifyOtherKeys off.
pub(crate) fn disable_modify_other_keys(fb: &mut Framebuffer, dispatch: &mut Dispatcher) {
    if dispatch.getparam(0, 0) == 4 {
        fb.ext.keyboard.set_modify_other_keys(0);
    }
}
