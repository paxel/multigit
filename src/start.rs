//! Starting multigit: loads config and history, then runs the window or
//! the terminal front end. Both programs, `multigit` and `multigit-tui`,
//! start here.

use crate::infrastructure::backend::GitBackend;
use crate::infrastructure::desktop::SystemDesktop;
use crate::infrastructure::launcher::{APP_ID, ICON_PNG};
use crate::infrastructure::store::{self, Paths};
use crate::tui::desktop::TerminalDesktop;
use crate::ui::{MultigitApp, app::App, style};
use std::process::ExitCode;
use std::sync::Arc;

/// Which front end to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Front {
    Window,
    Terminal,
}

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// Start this front end.
    Run(Front),
    /// Print the version and stop.
    Version,
    /// Print the usage and stop.
    Help,
    /// An argument multigit does not know: say so and stop.
    Unknown(String),
}

/// The flags multigit takes, for the usage and the error on an unknown one.
pub const USAGE: &str = "\
Usage: multigit [--tui]

  --tui       the terminal board instead of the window
  --version   print the version and exit
  --help      print this and exit";

impl Invocation {
    /// Read the arguments, the program name first. `--version` and `--help`
    /// win over everything else; an unknown argument stops the start.
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Self {
        let args: Vec<String> = args.into_iter().skip(1).collect();
        if args.iter().any(|a| a == "--version" || a == "-V") {
            return Self::Version;
        }
        if args.iter().any(|a| a == "--help" || a == "-h") {
            return Self::Help;
        }
        if let Some(unknown) = args.iter().find(|a| *a != "--tui") {
            return Self::Unknown(unknown.clone());
        }
        if args.is_empty() {
            Self::Run(Front::Window)
        } else {
            Self::Run(Front::Terminal)
        }
    }

    /// The line `--version` prints.
    pub fn version_line() -> String {
        format!("multigit {}", env!("CARGO_PKG_VERSION"))
    }

    /// The error an unknown argument gives.
    pub fn unknown_message(arg: &str) -> String {
        format!("multigit: unknown argument '{arg}'\n\n{USAGE}")
    }
}

/// Load config and history, then run `front` until it ends.
pub fn main(front: Front) -> ExitCode {
    let tui = front == Front::Terminal;
    let paths = Paths::from_env();
    init_tracing(tui, paths.as_ref());
    let config = match &paths {
        Some(p) => store::load_config(&p.config_file).map_err(|e| e.to_string()),
        None => Err(Paths::missing().to_owned()),
    };
    let history = paths
        .as_ref()
        .map(|p| store::load_history(&p.history_file))
        .unwrap_or_default();
    let result = if tui {
        run_terminal(config, paths, history)
    } else {
        run_window(config, paths, history)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("multigit: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Log to stderr in the window. In the terminal stderr is the screen: the
/// log goes to `tui.log` in the state folder, and only when `RUST_LOG` asks
/// for it.
fn init_tracing(tui: bool, paths: Option<&Paths>) {
    let filter = tracing_subscriber::EnvFilter::from_default_env();
    if !tui {
        tracing_subscriber::fmt().with_env_filter(filter).init();
        return;
    }
    if std::env::var_os("RUST_LOG").is_none() {
        return;
    }
    let Some(dir) = paths.and_then(|p| p.history_file.parent()) else {
        return;
    };
    let file = std::fs::create_dir_all(dir).and_then(|()| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("tui.log"))
    });
    if let Ok(file) = file {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(file))
            .init();
    }
}

type Loaded = Result<crate::domain::config::Config, String>;

fn run_terminal(
    config: Loaded,
    paths: Option<Paths>,
    history: crate::domain::history::History,
) -> Result<(), String> {
    let backend = Arc::new(GitBackend::default());
    let desktop = Arc::new(TerminalDesktop::default());
    let app = crate::tui::App::new(
        config,
        paths,
        history,
        backend,
        desktop.clone(),
        Arc::new(|| {}),
    );
    crate::tui::run(app, desktop).map_err(|e| e.to_string())
}

fn run_window(
    config: Loaded,
    paths: Option<Paths>,
    history: crate::domain::history::History,
) -> Result<(), String> {
    // Desktop entries are a freedesktop.org convention; macOS uses the .app bundle.
    #[cfg(all(unix, not(target_os = "macos")))]
    crate::infrastructure::launcher::register_in_background();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("multigit")
        .with_app_id(APP_ID)
        .with_inner_size([1200.0, 800.0]);
    match eframe::icon_data::from_png_bytes(ICON_PNG) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(e) => tracing::warn!("cannot load window icon: {e}"),
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "multigit",
        options,
        Box::new(move |cc| {
            style::apply(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            let notify = Arc::new(move || ctx.request_repaint());
            let backend = Arc::new(GitBackend::default());
            Ok(Box::new(MultigitApp {
                app: App::new(
                    config,
                    paths,
                    history,
                    backend,
                    Arc::new(SystemDesktop),
                    notify,
                ),
            }))
        }),
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_help_print_and_an_unknown_argument_is_refused() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let read = |list: &[&str]| Invocation::from_args(args(list));
        assert_eq!(read(&["multigit"]), Invocation::Run(Front::Window));
        assert_eq!(
            read(&["multigit", "--tui"]),
            Invocation::Run(Front::Terminal)
        );
        assert_eq!(read(&["multigit", "--version"]), Invocation::Version);
        assert_eq!(read(&["multigit", "-V"]), Invocation::Version);
        assert_eq!(read(&["multigit", "--tui", "--help"]), Invocation::Help);
        assert_eq!(read(&["multigit", "-h"]), Invocation::Help);
        assert_eq!(
            read(&["multigit", "--tiu"]),
            Invocation::Unknown("--tiu".to_owned())
        );
        assert_eq!(
            Invocation::version_line(),
            format!("multigit {}", env!("CARGO_PKG_VERSION"))
        );
        let message = Invocation::unknown_message("--tiu");
        assert!(message.contains("'--tiu'"));
        assert!(message.contains("--version"));
        assert!(message.contains("--help"));
        assert!(message.contains("--tui"));
    }
}
