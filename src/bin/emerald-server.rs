use clap::Parser;
use emerald::Vault;
use std::{net::SocketAddr, path::PathBuf};
#[derive(Parser)]
#[command(name = "emerald-server", version)]
struct Args {
    #[arg(long)]
    folder: PathBuf,
    #[arg(long, default_value = "127.0.0.1:7878")]
    listen: SocketAddr,
    /// Print a one-time pairing code at start. Type it, with the server's address, into
    /// Emerald's Settings › Sync on the new device instead of the token.
    #[arg(long)]
    pair: bool,
    /// The address other devices use to reach this server, such as
    /// `https://notes.example.org`. With --pair, also prints a QR code that Emerald on a
    /// phone scans to connect.
    #[arg(long)]
    public_url: Option<String>,
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let a = Args::parse();
    let token = std::env::var("EMERALD_TOKEN")?;
    anyhow::ensure!(
        token.len() >= 32,
        "Set EMERALD_TOKEN to a random secret of at least 32 characters"
    );
    let vault = Vault::new(a.folder, token)?;
    if a.pair {
        let code = vault.pairing.issue();
        println!("Pairing code: {code} (works once, for 10 minutes)");
        match &a.public_url {
            Some(url) => {
                let link = emerald::pair_link(&emerald::sync::normalize_server(url), &code, None);
                println!("Or scan this with Emerald on your phone:

{}
{link}", emerald::pairlink::qr_terminal(&link));
            }
            None => println!("Add --public-url <address> to also print a QR code for phones."),
        }
    }
    let app = emerald::api().with_state(vault);
    let listener = tokio::net::TcpListener::bind(a.listen).await?;
    // Hosting panels such as Pterodactyl wait for this line to mark the server as running.
    println!("Emerald server listening on {}", listener.local_addr()?);
    axum::serve(listener, app).with_graceful_shutdown(shutdown_signal()).await?;
    println!("Emerald server stopped");
    Ok(())
}

/// Ctrl+C or SIGTERM. In a container the server is PID 1, which ignores both unless it
/// handles them, so hosting panels such as Pterodactyl could only kill it.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    println!("Emerald server stopping");
}
