use clap::{Parser, Subcommand};
use serde_json::Value;
use tvbox_helper::bundle;
use tvbox_helper::config::{Config, ConfigStore};
use tvbox_helper::discover;
use tvbox_helper::upload;

#[derive(Debug, Parser)]
#[command(name = "tvbox_helper", about = "TVBOX助手 core logic, rewritten in Rust")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Fetch and decrypt a line configuration
    Ua { url: String },
    /// SHA-256 of the stripped, decrypted configuration
    Hash { url: String },
    /// Generate a local package on the Desktop
    Update {
        url: String,
        name: Option<String>,
        #[arg(long, default_value_t = 32)]
        concurrency: usize,
    },
    /// Download only the spider jar to the Desktop
    DownloadJar { url: String },
    /// Refresh an Aliyun drive refresh token
    Token { token: String },
    /// Discover TVBox devices on the LAN
    ScanIps {
        #[arg(long, default_value_t = 48)]
        concurrency: usize,
    },
    /// Push the Desktop tvbox folder to a device
    Push { ip: String },
    /// Send one action to a device
    Action { ip: String, data: String },
    /// Show the stored configuration
    ConfigGet,
    /// Delete the stored configuration
    ConfigClear,
}

fn normalize_base(input: &str) -> String {
    if input.starts_with("http://") || input.starts_with("https://") {
        input.to_owned()
    } else {
        format!("http://{input}")
    }
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let store = ConfigStore::new();
    let client = bundle::default_client();

    let result: Result<(), String> = match cli.command {
        Command::Ua { url } => match bundle::ua(&client, &url).await {
            Ok(text) => {
                println!("{text}");
                Ok(())
            }
            Err(e) => Err(e),
        },
        Command::Hash { url } => match bundle::get_hash_to_web(&client, &url).await {
            Ok(hash) => {
                println!("{hash}");
                Ok(())
            }
            Err(e) => Err(e),
        },
        Command::Update {
            url,
            name,
            concurrency,
        } => {
            let mut config = store.get();
            config.tvbox_folder_name = "tvbox".to_owned();
            match bundle::update_files(
                &client,
                &store,
                &url,
                name.as_deref().unwrap_or(""),
                &config,
                &bundle::output_base_dir(),
                concurrency,
            )
            .await
            {
                Ok(path) => {
                    println!("{path}");
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        Command::DownloadJar { url } => {
            match bundle::download_jar(&client, &url, &bundle::output_base_dir()).await {
                Ok(status) => {
                    println!("{status}");
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        Command::Token { token } => match bundle::refresh_token(&client, &token).await {
            Ok(next) => {
                println!("{next}");
                Ok(())
            }
            Err(e) => Err(e),
        },
        Command::ScanIps { concurrency } => {
            let result = discover::get_ips(9978, concurrency).await;
            println!("{}", serde_json::to_string_pretty(&result).unwrap());
            Ok(())
        }
        Command::Push { ip } => {
            let result =
                upload::push_to_android(&normalize_base(&ip), &client, &bundle::output_base_dir())
                    .await;
            println!("{}", serde_json::to_string_pretty(&result).unwrap());
            Ok(())
        }
        Command::Action { ip, data } => {
            let value: Value = match serde_json::from_str(&data) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("invalid JSON: {e}");
                    std::process::exit(2);
                }
            };
            let result = upload::action_to_android(&normalize_base(&ip), &client, &value).await;
            println!("{}", serde_json::to_string_pretty(&result).unwrap());
            Ok(())
        }
        Command::ConfigGet => {
            let config: Config = store.get();
            println!("{}", serde_json::to_string_pretty(&config).unwrap());
            Ok(())
        }
        Command::ConfigClear => store.delete().map_err(|e| e.to_string()),
    };

    if let Err(err) = result {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
