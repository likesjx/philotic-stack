//! `ig.task.lifecycle/1`: where an IntelliGraph task stands.
//!
//! Five values and no others. Whoever writes a task, reads it from a store,
//! signs it or shows it uses this type, so an unknown value stops at the first
//! of them instead of travelling on. Parsing is exact: no trimming, no change
//! of case and no default.
//!
//! This is the life of a task only. How a session ended, or what was decided
//! about a piece of work, are other vocabularies.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Name and version of this vocabulary. Adding, removing or redefining a value
/// makes a new version.
pub const CONTRACT: &str = "ig.task.lifecycle/1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskLifecycle {
    Pending,
    InProgress,
    Completed,
    Deferred,
    Blocked,
}

impl TaskLifecycle {
    pub const ALL: [Self; 5] = [
        Self::Pending,
        Self::InProgress,
        Self::Completed,
        Self::Deferred,
        Self::Blocked,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Deferred => "deferred",
            Self::Blocked => "blocked",
        }
    }

    /// Read a status written before this contract. For a person moving old
    /// tasks over, never for serving one: a reader that guessed here would
    /// hide the records that still need a decision.
    pub fn from_legacy(status: &str) -> Result<Self, LegacyStatus> {
        match status {
            "in-progress" => Ok(Self::InProgress),
            "done" => Err(LegacyStatus::NeedsOwner),
            "open" => Err(LegacyStatus::Ambiguous),
            other => other.parse().map_err(|_| LegacyStatus::Unknown),
        }
    }
}

impl fmt::Display for TaskLifecycle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The value is not repeated: it can come from a record nobody may see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownStatus;

impl fmt::Display for UnknownStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "status is not in {CONTRACT}")
    }
}

impl std::error::Error for UnknownStatus {}

impl FromStr for TaskLifecycle {
    type Err = UnknownStatus;

    fn from_str(status: &str) -> Result<Self, UnknownStatus> {
        Self::ALL
            .into_iter()
            .find(|known| known.as_str() == status)
            .ok_or(UnknownStatus)
    }
}

/// Why an old status has no automatic translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyStatus {
    /// `done` is `completed` only if the task's owner says so.
    NeedsOwner,
    /// `open` could be `pending` or `in_progress`.
    Ambiguous,
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_json_are_the_same_five_values() {
        let names = TaskLifecycle::ALL.map(TaskLifecycle::as_str);
        assert_eq!(
            names,
            ["pending", "in_progress", "completed", "deferred", "blocked"]
        );
        for status in TaskLifecycle::ALL {
            assert_eq!(status.as_str().parse(), Ok(status));
            let json = serde_json::to_value(status).unwrap();
            assert_eq!(json, status.as_str());
            assert_eq!(
                serde_json::from_value::<TaskLifecycle>(json).unwrap(),
                status
            );
        }
    }

    #[test]
    fn anything_else_is_refused_by_both() {
        for unknown in [
            "",
            "open",
            "done",
            "in-progress",
            "In_progress",
            "PENDING",
            " pending",
            "pending\n",
            "cancelled",
            "quota_exhausted",
        ] {
            assert_eq!(unknown.parse::<TaskLifecycle>(), Err(UnknownStatus));
            assert!(serde_json::from_value::<TaskLifecycle>(unknown.into()).is_err());
        }
        assert!(serde_json::from_value::<TaskLifecycle>(serde_json::Value::Null).is_err());
    }

    #[test]
    fn an_old_status_is_translated_only_where_it_is_certain() {
        use LegacyStatus::{Ambiguous, NeedsOwner, Unknown};
        let old = TaskLifecycle::from_legacy;
        assert_eq!(old("in-progress"), Ok(TaskLifecycle::InProgress));
        assert_eq!(old("done"), Err(NeedsOwner));
        assert_eq!(old("open"), Err(Ambiguous));
        for unknown in ["", "Done", "closed", "cancelled"] {
            assert_eq!(old(unknown), Err(Unknown));
        }
        for status in TaskLifecycle::ALL {
            assert_eq!(old(status.as_str()), Ok(status));
        }
    }
}
