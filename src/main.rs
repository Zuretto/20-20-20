mod app;
mod log;
mod notify;
mod presence;
mod scheduler;

use std::time::Duration;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::log::log;
use crate::notify::Notifier;
use crate::scheduler::{Config, Shared};

/// 20-20-20 eye-break reminder: every 20 minutes, look at something 20 feet
/// away for 20 seconds. Reminders are skipped when the camera sees nobody at
/// the laptop.
///
/// Launched from the 20-20-20.app bundle it runs as a menu bar app; from a
/// terminal it runs in the foreground.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Cli {
    /// Minutes between reminders. Slots are aligned to the clock
    /// (with 20: :00, :20, :40).
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=720))]
    interval: u32,

    /// Length of the break in seconds; a "back to work" notification follows.
    #[arg(long, default_value_t = 20)]
    look_seconds: u64,

    /// How long the camera may look for a face before deciding you're away.
    #[arg(long, default_value_t = 5)]
    camera_timeout: u64,

    /// Don't use the camera; always send the reminder.
    #[arg(long)]
    no_camera: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Run the reminder loop (default).
    Run,
    /// Run a single reminder cycle right now, then exit.
    Once,
    /// Only check the camera and print whether you were detected.
    CameraTest,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg = Config {
        interval_min: cli.interval,
        look_seconds: cli.look_seconds,
        camera_timeout: Duration::from_secs(cli.camera_timeout),
        use_camera: !cli.no_camera,
    };

    match cli.command {
        None if running_from_app_bundle() => app::run(cfg),
        None | Some(Command::Run) => {
            scheduler::run(&cfg, Notifier::Terminal, &Shared::default(), None);
            Ok(())
        }
        Some(Command::Once) => {
            scheduler::reminder_cycle(&cfg, Notifier::Terminal);
            Ok(())
        }
        Some(Command::CameraTest) => {
            let p = presence::detect(cfg.camera_timeout)?;
            log(&format!(
                "{} ({} frame(s) analysed)",
                if p.present {
                    "Face detected – you're at the laptop"
                } else {
                    "No face detected – you seem to be away"
                },
                p.frames
            ));
            Ok(())
        }
    }
}

fn running_from_app_bundle() -> bool {
    std::env::current_exe()
        .is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"))
}
