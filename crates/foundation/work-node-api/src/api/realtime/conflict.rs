//! V1 rejects unknown fields and error variants. The existing `conflict` error
//! carries a stable reason code in `message`. Older peers can still decode it
//! and fall back to a generic conflict. Never forward arbitrary peer text.

/// Public reasons for a confirmed session state conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionConflict {
    SkillState,
    SkillFile,
    SkillFormat,
    SkillName,
    SkillSize,
    SavedModel,
    SavedSelection,
    ResourcesPending,
    Busy,
    Changed,
    Other,
}

impl SessionConflict {
    const ALL: [Self; 11] = [
        Self::SkillState,
        Self::SkillFile,
        Self::SkillFormat,
        Self::SkillName,
        Self::SkillSize,
        Self::SavedModel,
        Self::SavedSelection,
        Self::ResourcesPending,
        Self::Busy,
        Self::Changed,
        Self::Other,
    ];

    /// Stable, namespaced V1 wire value. Never display this as a translated label.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::SkillState => "sessionConflict.skillState",
            Self::SkillFile => "sessionConflict.skillFile",
            Self::SkillFormat => "sessionConflict.skillFormat",
            Self::SkillName => "sessionConflict.skillName",
            Self::SkillSize => "sessionConflict.skillSize",
            Self::SavedModel => "sessionConflict.savedModel",
            Self::SavedSelection => "sessionConflict.savedSelection",
            Self::ResourcesPending => "sessionConflict.resourcesPending",
            Self::Busy => "sessionConflict.busy",
            Self::Changed => "sessionConflict.changed",
            Self::Other => "sessionConflict.other",
        }
    }

    /// Decode only known machine codes, without interpreting diagnostics.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.code() == code)
    }

    /// V1 receipt API retained for callers of `from_message(...).message()`.
    /// The sanitized message now contains the machine code.
    #[must_use]
    pub const fn message(self) -> &'static str {
        self.code()
    }

    fn legacy_message(self) -> &'static str {
        match self {
            Self::SkillState => {
                "Could not verify the session's loaded skills. Try again when the host is ready."
            }
            Self::SkillFile => "The selected skill could not be read as a bounded SKILL.md file.",
            Self::SkillFormat => "The selected SKILL.md has invalid YAML front matter.",
            Self::SkillName => "The name in SKILL.md does not match the requested skill.",
            Self::SkillSize => "The selected SKILL.md exceeds the 64 KiB limit.",
            Self::SavedModel => {
                "The saved provider or model is unavailable. Choose a model to continue."
            }
            Self::SavedSelection => "Could not read the saved session selection",
            Self::ResourcesPending => "Session resource changes are pending or blocked.",
            Self::Busy => "Session is busy",
            Self::Changed => "Session host changed while reading the transcript",
            Self::Other => "Session state conflict. Reload the conversation and check its history.",
        }
    }

    /// Adapt a confirmed conflict from a V1 node, stored receipt or native host.
    /// Only this boundary recognizes legacy diagnostics, always by exact match.
    #[must_use]
    pub fn from_message(message: &str) -> Self {
        if let Some(reason) = Self::from_code(message) {
            return reason;
        }
        match message {
            "Native session is in use" => Self::Busy,
            "The host did not confirm the requested provider and model" => Self::SavedModel,
            "resource operation pending or blocked; retry the same operation explicitly" => {
                Self::ResourcesPending
            }
            _ => Self::ALL
                .into_iter()
                .find(|reason| reason.legacy_message() == message)
                .unwrap_or(Self::Other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SessionConflict;

    #[test]
    fn conflict_codes_are_distinct_and_legacy_text_only_decodes_at_the_boundary() {
        for reason in SessionConflict::ALL {
            assert_eq!(SessionConflict::from_code(reason.code()), Some(reason));
            assert_eq!(SessionConflict::from_message(reason.code()), reason);
            assert_eq!(SessionConflict::from_code(reason.legacy_message()), None);
            assert_eq!(
                SessionConflict::from_message(reason.legacy_message()),
                reason
            );
        }
        for unknown in ["sessionConflict.newReason", "Session is busy /private"] {
            assert_eq!(SessionConflict::from_code(unknown), None);
            assert_eq!(
                SessionConflict::from_message(unknown),
                SessionConflict::Other
            );
        }
    }
}
