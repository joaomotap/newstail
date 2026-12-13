use std::{env, process::ExitCode};

fn main() -> ExitCode {
    match newstail::cli::run(env::args_os().collect()) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("newstail: {error:#}");
            ExitCode::FAILURE
        }
    }
}
