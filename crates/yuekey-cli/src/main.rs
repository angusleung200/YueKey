use anyhow::{Result, ensure};
use clap::{Args, Parser, Subcommand};
use std::{env, path::PathBuf};
use yuekey_core::{Settings, settings_path};
use yuekey_linux::{
    deployment::{Deployment, expand_home},
    dictation_service, dictation_setup,
};

#[derive(Parser)]
#[command(
    name = "quick-hk",
    version,
    about = "粵鍵 YueKey — Cantonese Quick input and offline dictation"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}
#[derive(Args)]
struct Common {
    #[arg(long,default_value="auto",value_parser=["auto","ibus","fcitx5","both"])]
    frontend: String,
    #[arg(long)]
    config: Option<PathBuf>,
    /// Use isolated HOME and XDG directories (testing).
    #[arg(long)]
    home: Option<PathBuf>,
}
#[derive(Subcommand)]
enum Commands {
    /// Stage, compile, and install per-user Rime configuration.
    Setup(Common),
    /// Recompile and deploy current preferences.
    Deploy(Common),
    /// Open settings, or edit preferences with --set.
    Configure {
        #[command(flatten)]
        common: Common,
        #[arg(long = "set", value_name = "KEY=VALUE")]
        assignments: Vec<String>,
        #[arg(long)]
        show: bool,
        #[arg(long, requires = "assignments")]
        no_deploy: bool,
    },
    /// Check dependencies and deployment status.
    Doctor {
        #[command(flatten)]
        common: Common,
        #[arg(long)]
        json: bool,
    },
    /// Restore unchanged managed files; preserve user data.
    Uninstall(Common),
    /// Back up and reset learning while input daemons are stopped.
    ResetLearning(Common),
    /// Set up or inspect CPU-only Cantonese dictation.
    Dictation {
        #[arg(value_parser=["setup","status","serve"])]
        action: String,
        #[arg(long,default_value="auto",value_parser=["auto","ibus","fcitx5"])]
        frontend: String,
        #[arg(long)]
        json: bool,
    },
}
fn isolate(common: &Common) -> Result<PathBuf> {
    if let Some(home) = &common.home {
        let home = std::path::absolute(expand_home(home))?;
        // CLI runs before spawning any threads. Environment changes are confined to this process.
        unsafe {
            env::set_var("HOME", &home);
            env::set_var("XDG_CONFIG_HOME", home.join(".config"));
            env::set_var("XDG_DATA_HOME", home.join(".local/share"));
            env::set_var("XDG_STATE_HOME", home.join(".local/state"));
            if common.config.is_none() {
                env::remove_var("QUICK_HK_CONFIG");
            }
        }
    }
    if let Some(config) = &common.config {
        let path = expand_home(config);
        unsafe {
            env::set_var("QUICK_HK_CONFIG", &path);
        }
        return Ok(path);
    }
    Ok(settings_path())
}
fn print_messages(messages: Vec<String>) {
    for m in messages {
        println!("{m}");
    }
}
fn run(cli: Cli) -> Result<bool> {
    match cli.command {
        Commands::Dictation {
            action,
            frontend,
            json: as_json,
        } => match action.as_str() {
            "setup" => {
                print_messages(dictation_setup::setup()?);
                Ok(true)
            }
            "serve" => {
                dictation_service::serve(&frontend)?;
                Ok(true)
            }
            _ => {
                let mut status = dictation_setup::status(true)?;
                status["service"] = dictation_service::live_status();
                status["desktop_extension"] = dictation_service::gnome_extension_status();
                if as_json {
                    println!("{}", serde_json::to_string_pretty(&status)?);
                } else {
                    println!(
                        "{} — CPU only",
                        status["model"].as_str().unwrap_or_default()
                    );
                    println!(
                        "Models: {}",
                        if status["ready"] == true {
                            "ready"
                        } else {
                            "run quick-hk dictation setup"
                        }
                    );
                    println!(
                        "Service: {}",
                        status["service"]["state"].as_str().unwrap_or("unavailable")
                    );
                    if status["service"]["desktop_ready"] == false {
                        println!(
                            "Desktop: {}",
                            if status["service"]["frontend"] == "fcitx5" {
                                "restart Fcitx5; run quick-hk dictation serve --frontend fcitx5."
                            } else {
                                "sign out and back in, then enable YueKey Dictation in Extensions."
                            }
                        );
                    }
                    if let Some(error) = status["service"]["error"].as_str()
                        && !error.is_empty()
                    {
                        println!("{error}");
                    }
                    if status["desktop_extension"]["update_pending"] == true {
                        println!(
                            "語音提示更新待載入：下次登入後生效。 · Microphone UI update pending: takes effect at the next login."
                        );
                    }
                }
                Ok(status["ready"] == true)
            }
        },
        Commands::Doctor {
            common,
            json: as_json,
        } => {
            let path = isolate(&common)?;
            let status = Deployment::from_env().doctor(&common.frontend, &path)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                for (name, check) in status["checks"].as_object().unwrap() {
                    println!(
                        "{} {name}: {}",
                        if check["ok"] == true { "OK" } else { "MISSING" },
                        check["detail"].as_str().unwrap_or_default()
                    );
                }
                for (name, target) in status["frontends"].as_object().unwrap() {
                    println!(
                        "{name}: managed={}, compiled={} ({})",
                        target["managed"],
                        target["compiled"],
                        target["directory"].as_str().unwrap_or_default()
                    );
                }
            }
            Ok(status["ok"] == true)
        }
        Commands::Uninstall(common) => {
            isolate(&common)?;
            print_messages(Deployment::from_env().uninstall(&common.frontend)?);
            Ok(true)
        }
        Commands::ResetLearning(common) => {
            isolate(&common)?;
            print_messages(Deployment::from_env().reset_learning(&common.frontend)?);
            Ok(true)
        }
        Commands::Setup(common) => {
            let path = isolate(&common)?;
            let s = Settings::load(&path)?;
            let messages = Deployment::from_env().deploy(&common.frontend, &s)?;
            s.save(&path)?;
            print_messages(messages);
            Ok(true)
        }
        Commands::Deploy(common) => {
            let path = isolate(&common)?;
            let s = Settings::load(&path)?;
            print_messages(Deployment::from_env().deploy(&common.frontend, &s)?);
            Ok(true)
        }
        Commands::Configure {
            common,
            assignments,
            show,
            no_deploy,
        } => {
            let path = isolate(&common)?;
            if show {
                print!("{}", Settings::load(&path)?.text());
                return Ok(true);
            }
            if assignments.is_empty() {
                #[cfg(feature = "ui")]
                {
                    yuekey_linux::backend::run_gui(path, &common.frontend)?;
                    return Ok(true);
                }
                #[cfg(not(feature = "ui"))]
                anyhow::bail!(
                    "This build has no settings window; build with the ui feature or use configure --set."
                );
            }
            ensure!(!assignments.is_empty(), "--no-deploy requires --set");
            let mut s = Settings::load(&path)?;
            for assignment in assignments {
                s.set(&assignment)?;
            }
            s.validate()?;
            let mut messages = if no_deploy {
                vec![]
            } else {
                Deployment::from_env().deploy(&common.frontend, &s)?
            };
            s.save(&path)?;
            messages.push(
                if no_deploy {
                    "Saved preferences. Run quick-hk deploy to apply."
                } else {
                    "Saved preferences."
                }
                .into(),
            );
            print_messages(messages);
            Ok(true)
        }
    }
}
fn main() {
    if env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", yuekey_core::VERSION);
        return;
    }
    let cli = Cli::parse();
    let code = match run(cli) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            eprintln!("quick-hk: {e:#}");
            1
        }
    };
    std::process::exit(code);
}
