//! Reader labels and the groups of readers who may compare notes.
use crate::error::CoreError;
use std::collections::BTreeSet;

pub const MAX_LABEL: usize = 200;

/// Labels are opaque to Dimmer; they only need to be bounded and printable.
pub fn validate_label(what: &str, label: &str) -> Result<(), CoreError> {
    if label.is_empty() || label.len() > MAX_LABEL || label.chars().any(char::is_control) {
        return Err(CoreError::invalid(format!(
            "{what} must be 1 to {MAX_LABEL} bytes of printable text"
        )));
    }
    Ok(())
}

/// Explicit groups, or one group of every reader when none are given.
/// A reader outside every explicit group is a group of its own.
pub struct Groups {
    explicit: Vec<BTreeSet<String>>,
    everyone: BTreeSet<String>,
}

impl Groups {
    pub fn new<'a>(
        explicit: &[Vec<String>],
        readers: impl Iterator<Item = &'a str>,
    ) -> Result<Self, CoreError> {
        let mut seen = BTreeSet::new();
        let mut groups = Vec::with_capacity(explicit.len());
        for group in explicit {
            if group.is_empty() {
                return Err(CoreError::invalid("a reader group is empty"));
            }
            let mut members = BTreeSet::new();
            for reader in group {
                validate_label("reader", reader)?;
                if !seen.insert(reader.clone()) {
                    return Err(CoreError::invalid(format!(
                        "reader {reader} is in more than one group"
                    )));
                }
                members.insert(reader.clone());
            }
            groups.push(members);
        }
        Ok(Self {
            explicit: groups,
            everyone: readers.map(str::to_owned).collect(),
        })
    }

    pub fn explicit(&self) -> bool {
        !self.explicit.is_empty()
    }

    pub fn members(&self, reader: &str) -> BTreeSet<String> {
        if self.explicit.is_empty() {
            return self.everyone.clone();
        }
        self.explicit
            .iter()
            .find(|g| g.contains(reader))
            .cloned()
            .unwrap_or_else(|| BTreeSet::from([reader.to_owned()]))
    }
}
