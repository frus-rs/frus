// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Which widgets' interaction state changed, frame by frame (milestone 857).
//!
//! A component kept from one frame to the next gives back what it painted (milestone 856) once
//! nothing it was painted from has moved, and part of that is every node's interaction state:
//! hovered, pressed, focused, a caret, a value or a colour in flight, a splash. Asking each
//! node made the check proportional to the screen. The runtime holds that state by widget, so
//! the question can be turned around: each frame, the widgets the runtime holds state for are
//! digested, and those whose digest changed are written down. A kept subtree none of whose
//! widgets were written down since it was last checked has the statuses it had then.

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};

use crate::interaction::WidgetId;
use crate::runtime::Runtime;

/// How many changes the log keeps. A subtree last checked before the oldest is asked node by
/// node, as before.
const LOG_LIMIT: usize = 1024;
/// How many changes a check reads before it would rather ask the nodes.
const SCAN_LIMIT: usize = 64;

/// The log of status changes, kept in the runtime.
#[derive(Default)]
pub(crate) struct StatusWatch {
    /// One per frame built (`observe`).
    pass: u64,
    /// The digest of each widget the runtime held state for at the last pass.
    last: HashMap<WidgetId, u64>,
    /// `(pass, widget)`: the widget's state changed between that pass and the one before.
    log: VecDeque<(u64, WidgetId)>,
    /// Changes of passes up to this one may have been dropped from the log.
    floor: u64,
}

impl StatusWatch {
    /// Starts a pass: digests the runtime's state, widget by widget, and writes down the
    /// widgets whose digest changed since the last pass.
    pub(crate) fn observe(&mut self, runtime: &Runtime) {
        let now = digests(runtime);
        self.pass += 1;
        let pass = self.pass;
        for (id, digest) in &now {
            if self.last.get(id) != Some(digest) {
                self.log.push_back((pass, *id));
            }
        }
        for id in self.last.keys() {
            if !now.contains_key(id) {
                self.log.push_back((pass, *id));
            }
        }
        while self.log.len() > LOG_LIMIT {
            if let Some((dropped, _)) = self.log.pop_front() {
                self.floor = dropped;
            }
        }
        self.last = now;
    }

    /// The current pass.
    pub(crate) fn pass(&self) -> u64 {
        self.pass
    }

    /// Whether none of `ids` (sorted `WidgetId::as_u64`) changed after pass `since`: `false` too when that cannot
    /// be told cheaply (the log was cut since, or holds too many changes to read).
    pub(crate) fn untouched_since(&self, since: u64, ids: &[u64]) -> bool {
        if since < self.floor {
            return false;
        }
        let mut read = 0;
        for &(pass, id) in self.log.iter().rev() {
            if pass <= since {
                return true;
            }
            read += 1;
            if read > SCAN_LIMIT || ids.binary_search(&id.as_u64()).is_ok() {
                return false;
            }
        }
        true
    }
}

/// Mixes `part` into the digest of `id`.
fn mix(out: &mut HashMap<WidgetId, u64>, id: WidgetId, tag: u8, part: impl Hash) {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tag.hash(&mut h);
    part.hash(&mut h);
    let digest = out.entry(id).or_insert(0);
    *digest = digest.rotate_left(7) ^ h.finish();
}

/// A digest of everything the runtime holds for each widget that a node's paint, or the
/// survey of a kept subtree, reads (`Builder::full_status`, `Builder::survey`). A widget the
/// runtime holds nothing for has no digest: its status follows from its configuration alone.
///
/// Every per-widget state `full_status` and `survey` read has to be digested here; a debug
/// build checks each subtree this lets through against its survey.
fn digests(runtime: &Runtime) -> HashMap<WidgetId, u64> {
    let mut out = HashMap::new();
    runtime.status_parts(&mut |id, tag, part| mix(&mut out, id, tag, part));
    out
}
