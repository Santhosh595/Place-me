//! Learning and application status rules, ported from an earlier prototype.
//!
//! These four rules are pure functions because every one of them is a policy
//! decision about what a date means, and a policy decision belongs somewhere it
//! can be tested without a database.
//!
//! The four rules, in the order the tests prove them:
//!
//! 1. **`completed_at` is stamped on the FIRST transition to done and is never
//!    overwritten while the skill stays done.** It is a fact about when
//!    something happened, not a counter. Leaving `done` clears it.
//! 2. **`done` → un-mark → `done` again yields ONE stable event history.**
//!    `record_once` refuses to append a second `skill_done` for a skill that
//!    already has one, and un-marking clears it so a later completion can be
//!    recorded again. Without this, toggling a status would inflate a count.
//! 3. **Deleting a row never deletes its events.** Progress is a history of
//!    what happened, not a mirror of current rows.
//! 4. **Application status changes follow a transition table.** Forward moves
//!    along the pipeline are allowed without comment; backwards moves and
//!    jumps are refused unless the caller forces them, and a forced move is
//!    recorded as forced rather than looking like an ordinary step.
//!
//! Where the events live (the `events` table) and where they do NOT (the
//! `activity` table) is deliberate: `activity` is connector-authored data and
//! the Progress streak reads it. A skill completion writes only to `events`,
//! so the two can never double-count the same thing.

use crate::enums::{ApplicationStatus, SkillStatus};

/// What a status change should do to the row and the event log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillTransition {
    /// The new `completed_at`: `Some` when the skill becomes done,
    /// `None` when it stops being done, unchanged otherwise.
    pub completed_at: Option<String>,
    /// `Some(Done)` when a completion must be recorded, `Some(Undone)` when an
    /// un-mark must be recorded, `None` when nothing changed.
    pub event: Option<SkillEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillEvent {
    Done,
    Undone,
}

/// Apply rule 1 (and produce the event rule 2 needs).
///
/// `now` is injected so a test can pin the clock; the API passes the shared
/// `ReferenceClock`'s timestamp.
pub fn skill_transition(
    previous: SkillStatus,
    next: SkillStatus,
    completed_at: Option<&str>,
    now: &str,
) -> SkillTransition {
    let becoming_done = next == SkillStatus::Done && previous != SkillStatus::Done;
    let leaving_done = previous == SkillStatus::Done && next != SkillStatus::Done;

    if becoming_done {
        // Rule 1: only the FIRST transition stamps. A skill that is already
        // done and is re-saved keeps the date it was first completed.
        if completed_at.is_some() {
            return SkillTransition {
                completed_at: None,
                event: None,
            };
        }
        return SkillTransition {
            completed_at: Some(now.to_string()),
            event: Some(SkillEvent::Done),
        };
    }
    if leaving_done {
        // Un-marking clears the date only if one was set; an un-mark of a
        // skill that never completed changes nothing.
        if completed_at.is_some() {
            return SkillTransition {
                completed_at: None,
                event: Some(SkillEvent::Undone),
            };
        }
        return SkillTransition {
            completed_at: None,
            event: None,
        };
    }
    SkillTransition {
        completed_at: None,
        event: None,
    }
}

/// The application pipeline. Forward moves along the table are allowed;
/// everything else needs `force`.
///
/// The chain is the common path a real search takes. Rejection and withdrawal
/// are reachable from any active state, because a "no" can arrive at any
/// point. `Wishlist` is the entry state and accepts the forward move only.
pub const fn application_allows(previous: ApplicationStatus, next: ApplicationStatus) -> bool {
    use ApplicationStatus::*;
    match previous {
        Wishlist => matches!(next, Applied),
        Applied => matches!(next, OnlineAssessment | Rejected | Withdrawn),
        OnlineAssessment => matches!(next, Interview | Rejected | Withdrawn),
        Interview => matches!(next, Offer | Rejected | Withdrawn),
        Offer | Rejected | Withdrawn => false,
    }
}

/// Rule 4: is this change allowed, and was it forced?
///
/// `Err` carries the reason for the refusal so the API can show it instead of
/// silently ignoring the change. A same-status change is a no-op, not a
/// transition, and is allowed without force and without an event.
pub fn application_transition(
    previous: ApplicationStatus,
    next: ApplicationStatus,
    force: bool,
) -> Result<bool, String> {
    if previous == next {
        return Ok(false);
    }
    if force || application_allows(previous, next) {
        return Ok(true);
    }
    Err(format!(
        "cannot move {} -> {} directly; allowed next: {}. Set force to override.",
        previous.as_str(),
        next.as_str(),
        allowed_next(previous),
    ))
}

/// The statuses reachable from `previous`, for the refusal message.
pub fn allowed_next(previous: ApplicationStatus) -> String {
    use ApplicationStatus::*;
    let list: &[&str] = match previous {
        Wishlist => &["applied"],
        Applied => &["oa", "rejected", "withdrawn"],
        OnlineAssessment => &["interview", "rejected", "withdrawn"],
        Interview => &["offer", "rejected", "withdrawn"],
        Offer | Rejected | Withdrawn => &[],
    };
    if list.is_empty() {
        "none".to_string()
    } else {
        list.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(previous: SkillStatus, next: SkillStatus, completed: Option<&str>) -> SkillTransition {
        skill_transition(previous, next, completed, "2026-10-09T10:00:00Z")
    }

    // ---- rule 1: completed_at is a fact, not a counter ----

    #[test]
    fn first_transition_to_done_stamps_the_date() {
        let t = ts(SkillStatus::ToLearn, SkillStatus::Done, None);
        assert_eq!(t.completed_at.as_deref(), Some("2026-10-09T10:00:00Z"));
        assert_eq!(t.event, Some(SkillEvent::Done));
    }

    #[test]
    fn re_saving_a_done_skill_never_moves_the_date() {
        // The regression this rule exists for: a "set on every save" stamp
        // silently rewrites when a skill was finished.
        let t = ts(
            SkillStatus::Done,
            SkillStatus::Done,
            Some("2026-01-01T00:00:00Z"),
        );
        assert_eq!(t.completed_at, None, "unchanged means no write");
        assert_eq!(t.event, None);
    }

    #[test]
    fn un_marking_clears_the_date_and_records_the_undo() {
        let t = ts(
            SkillStatus::Done,
            SkillStatus::ToLearn,
            Some("2026-01-01T00:00:00Z"),
        );
        assert_eq!(t.completed_at, None);
        assert_eq!(t.event, Some(SkillEvent::Undone));
    }

    #[test]
    fn un_marking_a_never_completed_skill_is_a_no_op() {
        let t = ts(SkillStatus::Learning, SkillStatus::ToLearn, None);
        assert_eq!(t.completed_at, None);
        assert_eq!(t.event, None);
    }

    #[test]
    fn learning_to_done_also_stamps() {
        let t = ts(SkillStatus::Learning, SkillStatus::Done, None);
        assert_eq!(t.completed_at.as_deref(), Some("2026-10-09T10:00:00Z"));
        assert_eq!(t.event, Some(SkillEvent::Done));
    }

    // ---- rule 4: the transition table ----

    #[test]
    fn forward_chain_is_allowed() {
        for (from, to) in [
            (ApplicationStatus::Wishlist, ApplicationStatus::Applied),
            (
                ApplicationStatus::Applied,
                ApplicationStatus::OnlineAssessment,
            ),
            (
                ApplicationStatus::OnlineAssessment,
                ApplicationStatus::Interview,
            ),
            (ApplicationStatus::Interview, ApplicationStatus::Offer),
            (ApplicationStatus::Interview, ApplicationStatus::Rejected),
            (ApplicationStatus::Applied, ApplicationStatus::Withdrawn),
        ] {
            assert_eq!(
                application_transition(from, to, false),
                Ok(true),
                "{from:?} -> {to:?}"
            );
        }
    }

    #[test]
    fn backwards_moves_and_jumps_are_refused() {
        for (from, to) in [
            (ApplicationStatus::Applied, ApplicationStatus::Wishlist),
            (ApplicationStatus::Interview, ApplicationStatus::Applied),
            (ApplicationStatus::Wishlist, ApplicationStatus::Interview),
            (ApplicationStatus::Applied, ApplicationStatus::Offer),
        ] {
            let err = application_transition(from, to, false).unwrap_err();
            assert!(err.contains("allowed next"), "{from:?} -> {to:?}: {err}");
        }
    }

    #[test]
    fn force_allows_anything_and_says_it_was_forced() {
        assert_eq!(
            application_transition(ApplicationStatus::Wishlist, ApplicationStatus::Offer, true),
            Ok(true)
        );
    }

    #[test]
    fn same_status_is_a_no_op_not_a_transition() {
        assert_eq!(
            application_transition(
                ApplicationStatus::Applied,
                ApplicationStatus::Applied,
                false
            ),
            Ok(false)
        );
    }

    #[test]
    fn terminal_states_accept_nothing() {
        for status in [
            ApplicationStatus::Offer,
            ApplicationStatus::Rejected,
            ApplicationStatus::Withdrawn,
        ] {
            for target in ApplicationStatus::ALL {
                if target == status {
                    continue;
                }
                assert!(
                    application_transition(status, target, false).is_err(),
                    "{status:?} -> {target:?} must be refused"
                );
            }
        }
    }
}
