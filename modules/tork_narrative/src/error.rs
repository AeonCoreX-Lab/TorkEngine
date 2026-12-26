use std::fmt;

/// Errors from parsing or running an Ink story. Unsupported Ink features
/// report [`NarrativeError::Unsupported`] when reached, never silently
/// produce wrong text.
#[derive(Clone, Debug, PartialEq)]
pub enum NarrativeError {
    /// The JSON is not a well-formed inklecate story.
    Parse(String),
    /// A real Ink feature outside this runtime's subset was reached.
    Unsupported(String),
    /// Variable read before assignment (and not declared in global decl).
    UndefinedVariable(String),
    /// `choose_choice_index` with an index that is not currently offered.
    InvalidChoice(usize),
    /// Divert/choice/count path does not resolve to a container.
    InvalidPath(String),
    /// Evaluation stack underflow — malformed story bytecode.
    StackUnderflow,
    /// Operation applied to values of the wrong type.
    TypeError(String),
    /// External function called without a registered Rust implementation.
    UnknownExternal(String),
    /// Execution exceeded the step budget (probable divert loop).
    StepLimit,
    /// Saved-state JSON could not be read back.
    SaveFormat(String),
}

impl fmt::Display for NarrativeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NarrativeError::Parse(m) => write!(f, "parse error: {m}"),
            NarrativeError::Unsupported(m) => write!(f, "unsupported Ink feature: {m}"),
            NarrativeError::UndefinedVariable(n) => write!(f, "undefined variable {n:?}"),
            NarrativeError::InvalidChoice(i) => write!(f, "invalid choice index {i}"),
            NarrativeError::InvalidPath(p) => write!(f, "invalid path {p:?}"),
            NarrativeError::StackUnderflow => write!(f, "evaluation stack underflow"),
            NarrativeError::TypeError(m) => write!(f, "type error: {m}"),
            NarrativeError::UnknownExternal(n) => {
                write!(f, "no external function registered as {n:?}")
            }
            NarrativeError::StepLimit => write!(f, "step limit exceeded (divert loop?)"),
            NarrativeError::SaveFormat(m) => write!(f, "save format error: {m}"),
        }
    }
}

impl std::error::Error for NarrativeError {}

pub type Result<T> = std::result::Result<T, NarrativeError>;
