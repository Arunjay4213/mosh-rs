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

//! Notifications on their way from the server's programs to the user
//! (mosh-rs, PLAN.md 13.3). The server numbers them from 1 and keeps the
//! newest few that the client has not acknowledged (`NotificationBacklog`); a
//! diff carries the ones between two states, so after an outage the client
//! gets what it missed. The client drops the numbers it already has
//! (`ReceivedNotifications`), because a diff can be sent again.

use std::collections::VecDeque;
use std::time::SystemTime;

use mosh_network::proto::host_buffers;
use mosh_terminal::Notification;

/// How many undelivered notifications each side keeps.
const KEPT: usize = 8;

/// What raised an `Unacknowledged`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnacknowledgedKind {
    /// A notification with text.
    Notification,
    /// A bell; there is no text.
    Bell,
}

/// The last notification or bell the user has not reacted to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unacknowledged {
    /// What it is.
    pub kind: UnacknowledgedKind,
    /// The title, cleaned and at most 128 bytes; may be empty.
    pub title: String,
    /// The body, cleaned and at most 512 bytes; may be empty.
    pub body: String,
    /// When the program raised it.
    pub time: SystemTime,
}

/// Is something waiting for the user?
#[derive(Clone, Debug, Default)]
enum Attention {
    /// No, or the user has typed since it was shown.
    #[default]
    None,
    /// Yes, but the client has not acknowledged it: this notification number
    /// or, for a bell, this bell count.
    Raised { what: Unacknowledged, number: u64 },
    /// Yes, and the client has shown it.
    Delivered { what: Unacknowledged },
}

/// Server side: see the module text.
#[derive(Debug, Default)]
pub struct NotificationBacklog {
    /// The newest ones, numbered up to `last`.
    items: VecDeque<Notification>,
    last: u64,
    /// Number of the last one a client has acknowledged.
    delivered: u64,
    /// `delivered` when this client took the session over. Diffs carry this
    /// one, because it never changes: the sender needs the same diff between
    /// two states each time it sends it.
    shown_before: u64,
    attention: Attention,
}

impl NotificationBacklog {
    /// Number of the newest notification.
    pub fn last(&self) -> u64 {
        self.last
    }

    /// A program raised a notification. `shown`: the client can show it.
    pub fn raise(&mut self, n: Notification, shown: bool) {
        let what = Unacknowledged {
            kind: UnacknowledgedKind::Notification,
            title: n.title.clone(),
            body: n.body.clone(),
            time: SystemTime::now(),
        };
        self.last += 1;
        self.items.push_back(n);
        if self.items.len() > KEPT {
            self.items.pop_front();
        }
        // A client that cannot show it never acknowledges its number.
        self.attention = if shown {
            Attention::Raised {
                what,
                number: self.last,
            }
        } else {
            Attention::Delivered { what }
        };
    }

    /// A program rang the bell; `count` is the new number of bells. A bell
    /// does not replace a text.
    pub fn bell(&mut self, count: u32) {
        if let Attention::Raised { what, .. } | Attention::Delivered { what } = &self.attention {
            if what.kind == UnacknowledgedKind::Notification {
                return;
            }
        }
        self.attention = Attention::Raised {
            what: Unacknowledged {
                kind: UnacknowledgedKind::Bell,
                title: String::new(),
                body: String::new(),
                time: SystemTime::now(),
            },
            number: count.into(),
        };
    }

    /// The client acknowledged a state with this newest notification and this
    /// many bells.
    pub fn acknowledged(&mut self, notified: u64, bells: u32) {
        if notified > self.delivered {
            self.delivered = notified;
            let undelivered = (self.last - notified) as usize;
            while self.items.len() > undelivered {
                self.items.pop_front();
            }
        }
        if let Attention::Raised { what, number } = &self.attention {
            let shown = match what.kind {
                UnacknowledgedKind::Notification => notified >= *number,
                UnacknowledgedKind::Bell => u64::from(bells) >= *number,
            };
            if shown {
                self.attention = Attention::Delivered { what: what.clone() };
            }
        }
    }

    /// The backlog for another client that takes the session over. It gets the
    /// notifications that were not delivered; what waits for the user no
    /// longer depends on what the client before it acknowledges. That one's
    /// last states keep the old backlog, which nothing changes any more.
    pub fn for_new_client(&self) -> NotificationBacklog {
        NotificationBacklog {
            items: self.items.clone(),
            last: self.last,
            delivered: self.delivered,
            shown_before: self.delivered,
            attention: match &self.attention {
                Attention::Raised { what, .. } => Attention::Delivered { what: what.clone() },
                other => other.clone(),
            },
        }
    }

    /// The user typed something.
    pub fn user_input(&mut self) {
        if let Attention::Delivered { .. } = self.attention {
            self.attention = Attention::None;
        }
    }

    /// See `Complete::last_unacknowledged_notification`.
    pub fn unacknowledged(&self) -> Option<Unacknowledged> {
        match &self.attention {
            Attention::None => None,
            Attention::Raised { what, .. } | Attention::Delivered { what } => Some(what.clone()),
        }
    }

    /// The notifications numbered above `from` up to `to` that are kept.
    pub fn message(&self, from: u64, to: u64) -> host_buffers::Notifications {
        let first = self.last + 1 - self.items.len() as u64;
        host_buffers::Notifications {
            last: Some(to),
            item: (first..)
                .zip(&self.items)
                .filter(|(number, _)| (from + 1..=to).contains(number))
                .map(|(_, n)| host_buffers::Notification {
                    title: n.title.clone(),
                    body: n.body.clone(),
                })
                .collect(),
            delivered: Some(self.shown_before.min(to)),
        }
    }
}

/// Client side: received notifications until the client takes them.
#[derive(Debug, Default)]
pub struct ReceivedNotifications {
    pending: VecDeque<Notification>,
    /// How many before `pending` were not kept.
    missed: u64,
    /// Number of the newest one received or missed.
    last: u64,
}

impl ReceivedNotifications {
    /// Adds the notifications this client does not have yet. The caller has
    /// checked that there are at most `last` items.
    pub(crate) fn receive(&mut self, n: &host_buffers::Notifications) {
        let last = n.last.unwrap_or(0);
        let first = last + 1 - n.item.len() as u64;
        // An earlier client may have shown the ones up to `delivered`.
        let known = self.last.max(n.delivered.unwrap_or(0).min(last));
        self.missed += first.saturating_sub(known + 1);
        for (number, item) in (first..).zip(&n.item) {
            if number <= self.last {
                continue;
            }
            // The text is cleaned again: the server is not trusted either.
            self.pending
                .extend(Notification::new(&item.title, &item.body));
            if self.pending.len() > KEPT {
                self.pending.pop_front();
                self.missed += 1;
            }
        }
        self.last = self.last.max(last);
    }

    /// Takes what arrived since the last call: how many were not kept, and
    /// then the others, oldest first.
    pub fn take(&mut self) -> (u64, VecDeque<Notification>) {
        (
            std::mem::take(&mut self.missed),
            std::mem::take(&mut self.pending),
        )
    }
}
