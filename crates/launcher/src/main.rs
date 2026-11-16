//! `prepstick`: the Prep Stick launcher.
//!
//! Finds the stick, picks a data folder, detects the hardware, starts the app server
//! in-process, opens the browser, then verifies the model and supervises llama-server
//! until Quit, ctrl-c, or the stick is removed.

// Release Windows builds have no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod backend;
mod cli;
mod engine;
mod hardware;
mod instance;
mod integrity;
mod logging;
mod model_cache;
mod procguard;
mod profile;
mod selection;
mod speech;
mod updates;

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let cli = cli::Cli::parse();
    if cli.apply.is_some() {
        // The flag exists so the hand-off contract is fixed; applying comes in U2.
        eprintln!("prepstick: {}", updates::MSG_APPLY_NOT_BUILT);
        return ExitCode::from(2);
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("prepstick: cannot start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let result = runtime.block_on(app::run(cli));
    // Do not wait on blocking tasks (a hash in progress) at exit.
    runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            eprintln!("prepstick: {e:#}");
            ExitCode::FAILURE
        }
    }
}
