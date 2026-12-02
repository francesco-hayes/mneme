use std::fmt;

/// Why an enhancement produced nothing to save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnhanceError {
    /// The meeting has no transcript lines (gap markers aside) and no notes.
    NothingToEnhance,
    /// The model's context is too small for this meeting, even split into
    /// parts: `needed` is the estimated tokens of the smallest prompt that
    /// would not fit, output room included.
    ContextTooSmall {
        context_tokens: usize,
        needed: usize,
    },
    /// The cancel flag was set.
    Cancelled,
    /// The model failed; the text says why.
    Model(String),
    /// The model wrote nothing (or only whitespace).
    EmptyOutput,
    /// The model copied transcript lines out instead of writing notes
    /// (issue 037 saw this on a meeting with speaker bleed).
    CopiedTranscript { copied_lines: usize, lines: usize },
    /// The notes lack the `Decisions` section, the `Action items` section
    /// or both (`true` for each one missing).
    MissingSections { decisions: bool, action_items: bool },
    /// The notes have `Action items` before `Decisions`.
    SectionsOutOfOrder,
}

impl fmt::Display for EnhanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EnhanceError::NothingToEnhance => {
                f.write_str("this meeting has no transcript and no notes to enhance")
            }
            EnhanceError::ContextTooSmall {
                context_tokens,
                needed,
            } => write!(
                f,
                "the model's context of {context_tokens} tokens is too small for this meeting \
                 (needs about {needed})"
            ),
            EnhanceError::Cancelled => f.write_str("enhancement was cancelled"),
            EnhanceError::Model(reason) => write!(f, "the notes model failed: {reason}"),
            EnhanceError::EmptyOutput => f.write_str("the notes model wrote nothing"),
            EnhanceError::CopiedTranscript {
                copied_lines,
                lines,
            } => write!(
                f,
                "the notes model copied the transcript instead of writing notes \
                 ({copied_lines} of {lines} lines)"
            ),
            EnhanceError::MissingSections {
                decisions,
                action_items,
            } => {
                let what = match (decisions, action_items) {
                    (true, true) => "the Decisions and Action items sections",
                    (true, false) => "a Decisions section",
                    _ => "an Action items section",
                };
                write!(f, "the notes model's output lacks {what}")
            }
            EnhanceError::SectionsOutOfOrder => {
                f.write_str("the notes model put Action items before Decisions")
            }
        }
    }
}

impl std::error::Error for EnhanceError {}
