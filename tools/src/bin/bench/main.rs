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
// Ported from: (new; test tooling)

//! bench: the PLAN.md section 5 performance targets, measured for mosh-rs
//! and mosh 1.4.0 side by side on this machine.
//!
//! bench [--only NAME] [--hour] [--json] [--rust-dir DIR]
//! bench --netem DIR [--only NAME] [--profiles P,P...] [--keys N] [--runs N] ...
//!
//! NAME is one of binary_size, startup, keystroke, seq, idle_cpu, rss;
//! with --netem (run through tools/bench/netem.sh, as root) one of setup,
//! keystroke, burst, stream, blackout.
//! See tools/bench/README.md for what each metric measures and its verdict.
//!
//! Unix only: on other targets the binary prints that and exits 1.

#[cfg(unix)]
mod unix;

#[cfg(unix)]
fn main() {
    unix::main();
}

#[cfg(not(unix))]
fn main() {
    eprintln!("bench is unix-only");
    std::process::exit(1);
}
