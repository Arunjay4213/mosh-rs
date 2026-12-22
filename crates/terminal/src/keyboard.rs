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

//! The keyboard modes programs ask for (mosh-rs, PLAN.md 13.3; upstream
//! ignores them): the kitty keyboard protocol and xterm's modifyOtherKeys.

/// Kitty's "disambiguate", "event types", "alternate keys", "all keys as
/// escape codes" and "associated text": every flag that exists.
pub const ALL_KITTY_FLAGS: u8 = 0b1_1111;

/// How the terminal should encode keys. The default is the old encoding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyboardMode {
    /// Kitty's progressive enhancement flags.
    pub kitty_flags: u8,
    /// xterm's modifyOtherKeys: 0 (off), 1 or 2.
    pub modify_other_keys: u8,
}

/// The kitty flags of one screen and the entries pushed below them.
#[derive(Clone, Copy, Debug, Default)]
struct KittyStack {
    current: u8,
    saved: [u8; KittyStack::DEPTH],
    depth: usize,
}

impl KittyStack {
    /// Entries kept; a push beyond them drops the oldest.
    const DEPTH: usize = 8;

    fn push(&mut self, flags: u8) {
        if self.depth == Self::DEPTH {
            self.saved.rotate_left(1);
            self.depth -= 1;
        }
        self.saved[self.depth] = self.current;
        self.depth += 1;
        self.current = flags;
    }

    fn pop(&mut self, count: usize) {
        if count > self.depth {
            *self = KittyStack::default();
        } else if count > 0 {
            self.depth -= count;
            self.current = self.saved[self.depth];
        }
    }

    /// `CSI = flags ; how u`.
    fn set(&mut self, flags: u8, how: i32) {
        self.current = match how {
            1 => flags,
            2 => self.current | flags,
            3 => self.current & !flags,
            _ => self.current,
        };
    }
}

/// Everything programs asked for, with separate kitty stacks for the main and
/// the alternate screen.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct KeyboardState {
    main: KittyStack,
    alternate: KittyStack,
    modify_other_keys: u8,
}

impl KeyboardState {
    fn stack(&mut self, alternate_screen: bool) -> &mut KittyStack {
        if alternate_screen {
            &mut self.alternate
        } else {
            &mut self.main
        }
    }

    pub(crate) fn push(&mut self, alternate_screen: bool, flags: i32) {
        self.stack(alternate_screen).push(kitty_flags(flags));
    }

    pub(crate) fn pop(&mut self, alternate_screen: bool, count: i32) {
        // getparam's values are 0..=65535.
        self.stack(alternate_screen).pop(count as usize);
    }

    pub(crate) fn set(&mut self, alternate_screen: bool, flags: i32, how: i32) {
        self.stack(alternate_screen).set(kitty_flags(flags), how);
    }

    pub(crate) fn set_modify_other_keys(&mut self, level: i32) {
        self.modify_other_keys = level.clamp(0, 2) as u8;
    }

    /// The mode of the screen that is shown.
    pub(crate) fn mode(&self, alternate_screen: bool) -> KeyboardMode {
        let stack = if alternate_screen {
            &self.alternate
        } else {
            &self.main
        };
        KeyboardMode {
            kitty_flags: stack.current,
            modify_other_keys: self.modify_other_keys,
        }
    }
}

/// The defined flags in a parameter.
fn kitty_flags(param: i32) -> u8 {
    (param & i32::from(ALL_KITTY_FLAGS)) as u8
}
