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
//
// Ported from: (none; crate root)

//! The mosh programs: `statesync` (the synchronized states, upstream
//! `src/statesync`), `client` and `server` (upstream `src/frontend`), and
//! `launcher` (upstream `scripts/mosh.pl`), plus the mosh-rs scrollback
//! extension (PLAN.md section 6). The executables `mosh`, `mosh-client` and
//! `mosh-server` are thin wrappers in `src/bin`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Upstream `BUILD_VERSION` (the `git describe` of the build there): the
/// package version, shown as `[build ...]` by `mosh`, `mosh-client` and
/// `mosh-server --version`.
pub const BUILD_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Text from a program or another host, made safe to print on a terminal
/// (mosh-rs, PLAN.md 13.1): without control characters and without the
/// characters that reorder text.
pub fn printable(s: &str) -> String {
    let reorders = |c| matches!(c, '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    s.chars()
        .filter(|&c| !c.is_control() && !reorders(c))
        .collect()
}

pub mod client;
pub mod launcher;
pub mod relay;
pub mod server;
pub mod statesync;
