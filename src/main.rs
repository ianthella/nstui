//! nstui entry point.
//!
//! With no arguments, the TUI shell starts (M3). `--version` and `-V`
//! print the version and exit, as in M1. Any other argument is an error.

use std::io::IsTerminal;
use std::process::ExitCode;

fn version_text() -> String {
    format!("nstui {}", env!("CARGO_PKG_VERSION"))
}

fn main() -> ExitCode {
    let arg = std::env::args_os().nth(1);
    let arg = arg.as_ref().map(|value| value.to_string_lossy());
    match arg.as_deref() {
        None => run_tui(),
        Some("--version" | "-V") => {
            println!("{}", version_text());
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("unknown argument: {other}. Run nstui --version to print the version.");
            ExitCode::from(2)
        }
    }
}

fn run_tui() -> ExitCode {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        eprintln!("nstui needs a terminal. Open a terminal and run nstui, or run nstui --version.");
        return ExitCode::from(2);
    }

    let config_path = match nstui::config::default_config_path() {
        Ok(path) => path,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    let config = match nstui::config::Config::load_from(&config_path) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };

    let mut app = nstui::app::App::new(config);
    match nstui::ui::run(&mut app, &config_path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::version_text;

    #[test]
    fn version_text_names_the_tool() {
        assert!(version_text().starts_with("nstui "));
    }
}
