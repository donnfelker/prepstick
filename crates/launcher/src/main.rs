//! `prepstick`: the Prep Stick launcher.
//!
//! Finds the stick, picks a data folder, detects the hardware, starts the app server
//! in-process, opens the browser, then verifies the model and supervises llama-server
//! until Quit, ctrl-c, or the stick is removed. Started outside a stick with a full
//! update file beside it, it shows the Install screen (the digital edition).

// Release Windows builds have no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod apply_mode;
mod backend;
mod cli;
mod engine;
mod hardware;
mod install_mode;
mod instance;
mod integrity;
mod logging;
mod model_cache;
mod procguard;
mod profile;
mod selection;
mod speech;
mod update_screen;
mod updates;

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let cli = cli::Cli::parse();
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
    let result = if cli.install {
        runtime.block_on(install_mode::run_cli(cli))
    } else if cli.apply.is_some() {
        runtime.block_on(apply_mode::run(cli))
    } else if let Some(file) = install_mode::wanted(&cli) {
        runtime.block_on(install_mode::run_screen(cli, file))
    } else if install_mode::wanted_moved(&cli) {
        runtime.block_on(install_mode::run_moved(cli))
    } else {
        runtime.block_on(app::run(cli))
    };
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
