use std::{
    collections::{HashMap, HashSet},
    fmt,
};

/// Represents a command emitted by a script.
#[derive(Debug, Clone)]
pub enum ScriptCommand {
    Move(MoveDirection),
    Sleep(f32),
    Dig(MoveDirection),
    Place(MoveDirection),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveDirection {
    Left,
    Top,
    Right,
    Down,
}

impl MoveDirection {
    pub fn from_str(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "left" => Some(Self::Left),
            "top" | "up" => Some(Self::Top),
            "right" => Some(Self::Right),
            "down" => Some(Self::Down),
            _ => None,
        }
    }
}

impl fmt::Display for MoveDirection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            MoveDirection::Left => "left",
            MoveDirection::Top => "top",
            MoveDirection::Right => "right",
            MoveDirection::Down => "down",
        };
        write!(f, "{text}")
    }
}

/// The kind of value a variable holds, named for players.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    Number,
    Decimal,
    Text,
    TrueFalse,
    Direction,
    Side,
}

/// Why a variable can't be used where it is used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableProblem {
    /// Never set before this point.
    NotSet,
    /// Set inside an `if`, `loop` or `while` (the keyword), and used after it.
    SetInside(&'static str),
    /// Set in some paths of an `if` but not in all of them.
    SetInSomePaths,
    /// Set in every path of an `if`, but as different kinds of value.
    DifferentKinds(ValueKind, ValueKind),
    /// Set again with a different kind of value.
    KindChanged { from: ValueKind, to: ValueKind },
}

/// High-level errors surfaced when running scripts.
#[derive(Debug)]
pub enum ScriptExecutionError {
    InvalidMoveDirection {
        direction: String,
    },
    InvalidSleepDuration,
    InvalidTurn {
        direction: String,
    },
    Engine(String),
    UnsupportedLanguage(String),
    /// A variable used where it can't be (Keystone).
    Variable {
        name: String,
        problem: VariableProblem,
    },
    NonAsciiOutsideText {
        line: usize,
        character: char,
    },
    #[allow(dead_code)]
    InvalidCommand(String),
}

impl fmt::Display for ScriptExecutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScriptExecutionError::InvalidMoveDirection { direction } => {
                write!(f, "Invalid move direction: {direction}")
            }
            ScriptExecutionError::InvalidSleepDuration => {
                write!(f, "sleep duration must be zero or greater.")
            }
            ScriptExecutionError::InvalidTurn { direction } => {
                write!(f, "turn needs left or right but got {direction}")
            }
            ScriptExecutionError::Engine(msg) => write!(f, "Script runtime error: {msg}"),
            ScriptExecutionError::UnsupportedLanguage(lang) => {
                write!(f, "Unsupported script language: {lang}")
            }
            ScriptExecutionError::Variable { name, problem } => {
                write!(f, "Variable '{name}' can't be used here: {problem:?}")
            }
            ScriptExecutionError::NonAsciiOutsideText { line, character } => {
                write!(
                    f,
                    "Line {line}: {character:?} can only be used inside \"\" (text)."
                )
            }
            ScriptExecutionError::InvalidCommand(msg) => {
                write!(f, "Invalid command: {msg}")
            }
        }
    }
}

/// Abstraction for executing player-authored scripts.
#[allow(dead_code)]
pub trait ScriptRunner: Send + Sync + 'static {
    fn run(
        &self,
        source: &str,
        allowed_commands: Option<&HashSet<String>>,
    ) -> Result<Vec<ScriptCommand>, ScriptExecutionError>;
}

/// Iterator-like interface for step-by-step command generation.
/// Implementations should be cheap to `next` and honor safety limits internally.
pub trait ScriptProgram: Send + Sync + 'static {
    /// Produces the next command, or None if finished.
    fn next(&mut self, state: &ScriptState) -> Option<ScriptCommand>;

    /// Returns and clears a runtime error raised after successful compilation.
    fn take_error(&mut self) -> Option<ScriptExecutionError> {
        None
    }
}

/// Compiles a script into a step-executable program.
pub trait ScriptStepper: Send + Sync + 'static {
    fn compile_step(
        &self,
        source: &str,
        allowed_commands: Option<&HashSet<String>>,
    ) -> Result<Box<dyn ScriptProgram>, ScriptExecutionError>;

    fn reset_signals(&self);
}

#[derive(Debug, Clone)]
pub enum ScriptStateValue {
    Bool(bool),
    Float(f32),
}

impl ScriptStateValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            ScriptStateValue::Bool(value) => Some(*value),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn as_float(&self) -> Option<f32> {
        match self {
            ScriptStateValue::Float(value) => Some(*value),
            _ => None,
        }
    }
}

impl From<bool> for ScriptStateValue {
    fn from(value: bool) -> Self {
        ScriptStateValue::Bool(value)
    }
}

impl From<f32> for ScriptStateValue {
    fn from(value: f32) -> Self {
        ScriptStateValue::Float(value)
    }
}

pub type ScriptState = HashMap<String, ScriptStateValue>;

pub const PLAYER_TOUCHED_STATE_KEY: &str = "player-touched";
pub const RAND_STATE_KEY: &str = "rand";
