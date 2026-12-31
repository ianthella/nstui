//! Terminal setup and restore. M3.
//!
//! The release profile sets panic = "abort" (M1), so a drop guard alone
//! would not run on a panic. Restore is therefore installed twice: as a
//! panic hook, which runs before the abort, and as a drop guard for normal
//! and unwinding exits. Both paths call the same restore sequence and both
//! are idempotent, so running them in either order is safe.

use crossterm::cursor;
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::terminal;
use crossterm::{execute, ExecutableCommand};
use std::fmt;
use std::io::{self, Write};

/// Typed terminal errors. Display states what failed and what to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiError {
    /// Setting up or restoring the terminal failed.
    Terminal(String),
    /// Writing to the terminal failed.
    Io(String),
}

impl fmt::Display for UiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UiError::Terminal(reason) => write!(
                f,
                "terminal setup failed: {reason}. Run nstui in a terminal and try again."
            ),
            UiError::Io(reason) => write!(
                f,
                "terminal output failed: {reason}. Close other programs using this terminal and try again."
            ),
        }
    }
}

impl std::error::Error for UiError {}

impl From<io::Error> for UiError {
    fn from(err: io::Error) -> Self {
        UiError::Io(err.to_string())
    }
}

/// Restore the terminal on a writer: leave the alternate screen, stop
/// mouse capture, show the cursor, and disable raw mode. Best effort where
/// the panic hook uses it: every step is attempted even if one fails,
/// because a half restored terminal is worse than a reported failure.
fn restore_on<W: Write>(writer: &mut W) -> Result<(), UiError> {
    let mut first_error: Option<UiError> = None;
    let mut note = |result: Result<(), UiError>| {
        if let Err(err) = result {
            if first_error.is_none() {
                first_error = Some(err);
            }
        }
    };
    note(
        execute!(
            writer,
            DisableMouseCapture,
            cursor::Show,
            terminal::LeaveAlternateScreen
        )
        .map_err(|err| UiError::Terminal(err.to_string())),
    );
    note(terminal::disable_raw_mode().map_err(|err| UiError::Terminal(err.to_string())));
    match first_error {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

/// The panic hook body: restore on stdout, ignoring errors. A panic is
/// already being reported by the default hook, and there is no useful
/// recovery left to attempt.
fn restore_after_panic() {
    let mut stdout = io::stdout();
    let _ = restore_on(&mut stdout);
}

/// Owns the terminal mode. Dropping it restores the terminal.
#[derive(Debug)]
pub struct TerminalGuard {
    restored: bool,
}

impl TerminalGuard {
    /// Enter raw mode, the alternate screen, and mouse capture, then
    /// install the restore panic hook. On any failure the partial setup is
    /// rolled back before the error is returned.
    pub fn install() -> Result<Self, UiError> {
        let mut stdout = io::stdout();
        let setup = (|| -> Result<(), UiError> {
            terminal::enable_raw_mode().map_err(|err| UiError::Terminal(err.to_string()))?;
            stdout
                .execute(terminal::EnterAlternateScreen)
                .map_err(|err| UiError::Terminal(err.to_string()))?;
            stdout
                .execute(EnableMouseCapture)
                .map_err(|err| UiError::Terminal(err.to_string()))?;
            stdout
                .execute(cursor::Hide)
                .map_err(|err| UiError::Terminal(err.to_string()))?;
            Ok(())
        })();
        if let Err(err) = setup {
            let _ = restore_on(&mut stdout);
            return Err(err);
        }

        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_after_panic();
            previous_hook(info);
        }));
        Ok(TerminalGuard { restored: false })
    }

    /// Restore the terminal now. Idempotent: a second call is a no-op.
    pub fn restore(&mut self) -> Result<(), UiError> {
        if self.restored {
            return Ok(());
        }
        self.restored = true;
        let mut stdout = io::stdout();
        restore_on(&mut stdout)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if !self.restored {
            self.restored = true;
            let mut stdout = io::stdout();
            let _ = restore_on(&mut stdout);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{restore_on, UiError};
    use std::io::{self, Write};

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn restore_attempts_every_step_and_reports_the_first_failure() {
        let mut writer = FailingWriter;
        match restore_on(&mut writer) {
            Err(UiError::Terminal(_)) => {}
            other => panic!("expected a terminal error, got {other:?}"),
        }
    }
}
