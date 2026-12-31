//! nstui entry point.

mod api;
mod app;
mod config;
mod http;
mod ui;
mod update;

use std::process::ExitCode;

fn version_text() -> String {
    format!("nstui {}", env!("CARGO_PKG_VERSION"))
}

fn main() -> ExitCode {
    let arg = std::env::args_os().nth(1);
    let arg = arg.as_ref().map(|value| value.to_string_lossy());
    match arg.as_deref() {
        None => ExitCode::SUCCESS,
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

#[cfg(test)]
mod tests {
    use super::version_text;

    #[test]
    fn version_text_names_the_tool() {
        assert!(version_text().starts_with("nstui "));
    }
}
