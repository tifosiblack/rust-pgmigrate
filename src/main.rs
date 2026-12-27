use std::process::ExitCode;

use clap::Parser;
use pgmigrate::{cli::Cli, log};

fn main() -> ExitCode {
    match Cli::parse().run() {
        Ok(code) => code,
        Err(error) => {
            if !log::already_logged(&error) {
                log::error(format!("{error:?}"));
            }
            ExitCode::FAILURE
        }
    }
}
