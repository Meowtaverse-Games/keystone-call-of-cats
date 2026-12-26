use crate::util::script_types::{
    MoveDirection, PLAYER_TOUCHED_STATE_KEY, ScriptCommand, ScriptExecutionError, ScriptProgram,
    ScriptRunner, ScriptState, ScriptStateValue, ScriptStepper, ValueKind, VariableProblem,
};
use keystone_lang::*;
use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
};

#[derive(Clone, Default)]
struct StandardApi {
    inner: Arc<Mutex<ScriptState>>,
    shared_signals: Arc<Mutex<HashSet<String>>>,
}

impl ExternalApi for StandardApi {
    fn is_touched(&self) -> bool {
        let state = self.inner.lock().unwrap();
        state
            .get(PLAYER_TOUCHED_STATE_KEY)
            .and_then(ScriptStateValue::as_bool)
            .unwrap_or(false)
    }

    fn is_empty(&self, dir: Direction) -> bool {
        let key = format!("is-empty-{}", dir_to_str(dir));
        let state = self.inner.lock().unwrap();
        state.get(&key).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    fn send_signal(&self, channel: &str) {
        if let Ok(mut g) = self.shared_signals.lock() {
            g.insert(channel.to_owned());
        }
    }

    fn receive_signal(&self, channel: &str) -> bool {
        if let Ok(mut g) = self.shared_signals.lock() {
            g.remove(channel)
        } else {
            false
        }
    }
}

impl StandardApi {
    fn write(&self, state: &ScriptState) {
        if let Ok(mut inner) = self.inner.lock() {
            *inner = state.clone();
        }
    }
}

#[derive(Clone)]

pub struct KeystoneScriptExecutor {
    api: StandardApi,
}

impl KeystoneScriptExecutor {
    pub fn new(inner_state: ScriptState, shared_signals: Arc<Mutex<HashSet<String>>>) -> Self {
        Self {
            api: StandardApi {
                inner: Arc::new(Mutex::new(inner_state)),
                shared_signals,
            },
        }
    }
}

impl Default for KeystoneScriptExecutor {
    fn default() -> Self {
        let isolated_signals = Arc::new(Mutex::new(HashSet::new()));
        Self::new(ScriptState::default(), isolated_signals)
    }
}

impl ScriptRunner for KeystoneScriptExecutor {
    #[allow(dead_code, unused)]
    fn run(
        &self,
        source: &str,
        allowed_commands: Option<&HashSet<String>>,
    ) -> Result<Vec<ScriptCommand>, ScriptExecutionError> {
        Err(ScriptExecutionError::UnsupportedLanguage(
            "Keystone scripting is not yet implemented".to_string(),
        ))
    }
}

impl ScriptStepper for KeystoneScriptExecutor {
    fn compile_step(
        &self,
        source: &str,
        allowed_commands: Option<&HashSet<String>>,
    ) -> Result<Box<dyn ScriptProgram>, ScriptExecutionError> {
        if let Some(allowed_commands) = allowed_commands {
            validate_allowed_commands(source, allowed_commands).map_err(map_error)?;
        }

        let mut preflight_api_inner = self.api.clone();
        preflight_api_inner.shared_signals =
            Arc::new(std::sync::Mutex::new(std::collections::HashSet::new()));
        let preflight_api_dyn = Arc::new(preflight_api_inner) as Arc<dyn ExternalApi + Send + Sync>;

        let preflight_iter = eval(source, preflight_api_dyn).map_err(map_error)?;

        let max_step = 100000;
        let mut step = 0;
        for res in preflight_iter {
            step += 1;
            if max_step < step {
                break;
            }
            if let Err(e) = res {
                return Err(map_error(e));
            }
        }
        let real_api_dyn = Arc::new(self.api.clone()) as Arc<dyn ExternalApi + Send + Sync>;
        let real_iter = eval(source, real_api_dyn).map_err(map_error)?;

        Ok(Box::new(KeystoneScriptProgram::spawn(
            real_iter,
            self.api.clone(),
        )))
    }

    fn reset_signals(&self) {
        if let Ok(mut signals) = self.api.shared_signals.lock() {
            signals.clear();
        }
    }
}

struct KeystoneScriptProgram {
    receiver: Mutex<Receiver<Option<ScriptCommand>>>,
    stop_flag: Arc<AtomicBool>,
    api: StandardApi,
    resume_tx: mpsc::SyncSender<()>,
}

impl KeystoneScriptProgram {
    fn spawn(iter: EventIterator, api: StandardApi) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_flag_inner = stop_flag.clone();

        let (tx, rx) = mpsc::sync_channel::<Option<ScriptCommand>>(1);
        let (resume_tx, resume_rx) = mpsc::sync_channel::<()>(0);

        std::thread::spawn(move || {
            let mut iter = iter;

            loop {
                if stop_flag_inner.load(Ordering::SeqCst) {
                    break;
                }

                if resume_rx.recv().is_err() {
                    break;
                }

                match iter.next() {
                    Some(event) => {
                        let command = map_event(event.expect("script error"));
                        if tx.send(command).is_err() {
                            break;
                        }
                    }
                    None => {
                        break;
                    }
                }
            }
            let _ = tx.send(None);
        });

        Self {
            receiver: Mutex::new(rx),
            api,
            stop_flag,
            resume_tx,
        }
    }
}

impl ScriptProgram for KeystoneScriptProgram {
    fn next(&mut self, state: &ScriptState) -> Option<ScriptCommand> {
        if self.stop_flag.load(Ordering::SeqCst) {
            return None;
        }

        self.api.write(state);

        if self.resume_tx.send(()).is_err() {
            return None;
        }

        if let Ok(rx) = self.receiver.lock() {
            rx.recv().ok().flatten()
        } else {
            None
        }
    }
}

fn map_event(event: Event) -> Option<ScriptCommand> {
    match event {
        Event::Move(dir) => Some(ScriptCommand::Move(map_direction(dir)?)),
        Event::Sleep(duration) => Some(ScriptCommand::Sleep(duration)),
        Event::Dig(dir) => Some(ScriptCommand::Dig(map_direction(dir)?)),
        Event::Place(dir) => Some(ScriptCommand::Place(map_direction(dir)?)),
        _ => None,
    }
}

fn map_direction(dir: Direction) -> Option<MoveDirection> {
    match dir {
        Direction::Up => Some(MoveDirection::Top),
        Direction::Down => Some(MoveDirection::Down),
        Direction::Left => Some(MoveDirection::Left),
        Direction::Right => Some(MoveDirection::Right),
        _ => None,
    }
}

fn map_error(err: Error) -> ScriptExecutionError {
    match err {
        Error::InvalidOperandType { op, typ } => ScriptExecutionError::Engine(format!(
            "Cannot use type {} with operator '{}'",
            type_to_str(typ),
            op_to_str(op)
        )),
        Error::InvalidUnaryOperandType { op, typ } => ScriptExecutionError::Engine(format!(
            "Cannot use type {} with operator '{}'",
            type_to_str(typ),
            uop_to_str(op)
        )),
        Error::MismatchedTypes { op, left, right } => ScriptExecutionError::Engine(format!(
            "{} and {} cannot be used together with operator '{}'",
            type_to_str(left),
            type_to_str(right),
            op_to_str(op)
        )),
        Error::NameError { name } => ScriptExecutionError::Variable {
            name,
            problem: VariableProblem::NotSet,
        },
        Error::OutOfScope { name, reason } => ScriptExecutionError::Variable {
            name,
            problem: match reason {
                OutOfScopeReason::SetInside(block) => VariableProblem::SetInside(match block {
                    Block::If => "if",
                    Block::Loop => "loop",
                    Block::While => "while",
                }),
                OutOfScopeReason::SetInSomeBranches => VariableProblem::SetInSomePaths,
                OutOfScopeReason::DifferentTypes {
                    then_type,
                    else_type,
                } => VariableProblem::DifferentKinds(value_kind(then_type), value_kind(else_type)),
            },
        },
        Error::TypeChanged { name, from, to } => ScriptExecutionError::Variable {
            name,
            problem: VariableProblem::KindChanged {
                from: value_kind(from),
                to: value_kind(to),
            },
        },
        Error::NonAsciiOutsideString { line, character } => {
            ScriptExecutionError::NonAsciiOutsideText { line, character }
        }
        Error::SyntaxError { messages } => {
            ScriptExecutionError::Engine(format!("Syntax error occurred. {}", messages[0]))
        }
        Error::TooLargeNumber => ScriptExecutionError::Engine("Too large Number used.".to_string()),
        Error::UnexpectedType {
            statement,
            found_type,
        } => ScriptExecutionError::Engine(format!(
            "Unexpected type '{}' in statement '{}'",
            type_to_str(found_type),
            statement
        )),
        Error::ZeroDivisionError => {
            ScriptExecutionError::Engine("Cannot divide by zero.".to_string())
        }
        Error::ArgError {
            called,
            expected,
            got,
        } => ScriptExecutionError::Engine(format!(
            "{} expected {} args, but got {}",
            called, expected, got
        )),
        Error::InvalidTurn { direction } => ScriptExecutionError::InvalidTurn {
            direction: keyword(direction).to_string(),
        },
        Error::CommandNotAllowed { command } => ScriptExecutionError::InvalidCommand(format!(
            "Command '{command}' is not allowed for this stone."
        )),
    }
}

fn value_kind(typ: Type) -> ValueKind {
    match typ {
        Type::Uint => ValueKind::Number,
        Type::Float => ValueKind::Decimal,
        Type::String => ValueKind::Text,
        Type::Boolean => ValueKind::TrueFalse,
        Type::Direction => ValueKind::Direction,
        Type::Side => ValueKind::Side,
    }
}

fn type_to_str(typ: Type) -> String {
    match typ {
        Type::Uint => "Uint".to_string(),
        Type::Float => "Float".to_string(),
        Type::String => "String".to_string(),
        Type::Boolean => "Boolean".to_string(),
        Type::Direction => "Direction".to_string(),
        Type::Side => "Side".to_string(),
    }
}

fn op_to_str(op: Op) -> String {
    match op {
        Op::Add => "+".to_string(),
        Op::Sub => "-".to_string(),
        Op::Mul => "*".to_string(),
        Op::Div => "/".to_string(),
        Op::And => "and".to_string(),
        Op::Or => "or".to_string(),
        Op::Eq => "==".to_string(),
        Op::Ge => ">=".to_string(),
        Op::Gt => ">".to_string(),
        Op::Le => "<=".to_string(),
        Op::Lt => "<".to_string(),
        Op::Neq => "!=".to_string(),
    }
}

fn uop_to_str(op: UnaryOp) -> String {
    match op {
        UnaryOp::Not => "not".to_string(),
    }
}

fn keyword(dir: Direction) -> &'static str {
    match dir {
        Direction::Left => "left",
        Direction::Right => "right",
        Direction::Forward => "forward",
        Direction::Back => "back",
        Direction::Up => "up",
        Direction::Down => "down",
    }
}

fn dir_to_str(dir: Direction) -> String {
    match dir {
        Direction::Up => String::from("top"),
        Direction::Down => String::from("down"),
        Direction::Left => String::from("left"),
        Direction::Right => String::from("right"),
        _ => String::from("unknown"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_oversized_integer_literals_as_syntax_errors() {
        let executor = KeystoneScriptExecutor::default();

        let result = executor.compile_step("move 99999999999", None);

        assert!(matches!(
            result,
            Err(ScriptExecutionError::Engine(message)) if message.contains("Syntax error")
        ));
    }

    #[test]
    fn rejects_disallowed_commands_inside_unexecuted_keystone_branches() {
        let executor = KeystoneScriptExecutor::default();
        let allowed_commands = HashSet::from(["move".to_string(), "sleep".to_string()]);

        let result = executor.compile_step("if false\n    dig down\nend", Some(&allowed_commands));

        assert!(matches!(
            result,
            Err(ScriptExecutionError::InvalidCommand(message)) if message.contains("dig")
        ));
    }

    #[test]
    fn maps_place_events_to_place_commands() {
        assert!(matches!(
            map_event(Event::Place(Direction::Right)),
            Some(ScriptCommand::Place(MoveDirection::Right))
        ));
    }

    #[test]
    fn reset_signals_drops_signals_from_a_previous_run() {
        let executor = KeystoneScriptExecutor::default();
        let state = ScriptState::default();
        let receiver_source = "receive \"go\"\nmove right";

        let mut sender = executor.compile_step("send \"go\"", None).unwrap();
        assert!(sender.next(&state).is_none());
        let mut receiver = executor.compile_step(receiver_source, None).unwrap();
        assert!(receiver.next(&state).is_none());
        assert!(matches!(
            receiver.next(&state),
            Some(ScriptCommand::Move(MoveDirection::Right))
        ));

        let mut sender = executor.compile_step("send \"go\"", None).unwrap();
        assert!(sender.next(&state).is_none());
        executor.reset_signals();
        let mut receiver = executor.compile_step(receiver_source, None).unwrap();
        for _ in 0..5 {
            assert!(receiver.next(&state).is_none());
        }
    }

    #[test]
    fn rejects_send_and_receive_without_the_capability() {
        let executor = KeystoneScriptExecutor::default();
        let move_only = HashSet::from(["move".to_string()]);

        for (source, command) in [("send \"go\"", "send"), ("receive \"go\"", "receive")] {
            assert!(matches!(
                executor.compile_step(source, Some(&move_only)),
                Err(ScriptExecutionError::InvalidCommand(message)) if message.contains(command)
            ));
        }
    }

    #[test]
    fn turn_without_left_or_right_is_an_error_instead_of_a_crash() {
        let executor = KeystoneScriptExecutor::default();

        assert!(executor.compile_step("turn left\nturn right", None).is_ok());
        for (source, direction) in [
            ("turn up", "up"),
            ("turn down", "down"),
            ("turn forward", "forward"),
            ("turn back", "back"),
            ("d = up\nturn d", "up"),
        ] {
            match executor.compile_step(source, None) {
                Err(ScriptExecutionError::InvalidTurn { direction: got }) => {
                    assert_eq!(got, direction, "{source:?}")
                }
                Err(other) => panic!("{source:?} gave {other:?}"),
                Ok(_) => panic!("{source:?} was accepted"),
            }
        }
    }

    #[test]
    fn reports_japanese_outside_text_with_its_line() {
        let executor = KeystoneScriptExecutor::default();

        assert!(executor.compile_step("print \"ねこ\"", None).is_ok());
        assert!(matches!(
            executor.compile_step("print 1\nねこ = 1", None),
            Err(ScriptExecutionError::NonAsciiOutsideText {
                line: 2,
                character: 'ね'
            })
        ));
    }

    #[test]
    fn variable_errors_say_why_the_variable_cant_be_used() {
        use crate::util::script_types::{ValueKind, VariableProblem};

        let executor = KeystoneScriptExecutor::default();
        let problem = |source: &str| match executor.compile_step(source, None) {
            Err(ScriptExecutionError::Variable { name, problem }) => {
                assert_eq!(name, "x", "{source:?}");
                problem
            }
            Err(other) => panic!("{source:?} gave {other:?}"),
            Ok(_) => panic!("{source:?} should be an error"),
        };

        assert_eq!(problem("print x"), VariableProblem::NotSet);
        assert_eq!(
            problem("loop 2\n    x = 1\nend\nprint x"),
            VariableProblem::SetInside("loop")
        );
        assert_eq!(
            problem("while false\n    x = 1\nend\nprint x"),
            VariableProblem::SetInside("while")
        );
        assert_eq!(
            problem("if true\n    x = 1\nend\nprint x"),
            VariableProblem::SetInside("if")
        );
        assert_eq!(
            problem("if true\n    x = 1\nelse\n    print 1\nend\nprint x"),
            VariableProblem::SetInSomePaths
        );
        assert_eq!(
            problem("if true\n    x = 1\nelse\n    x = \"a\"\nend\nprint x"),
            VariableProblem::DifferentKinds(ValueKind::Number, ValueKind::Text)
        );
        assert_eq!(
            problem("x = 1\nx = true"),
            VariableProblem::KindChanged {
                from: ValueKind::Number,
                to: ValueKind::TrueFalse
            }
        );
    }
}
