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
        println!("Pairing code: {} (works once, for 10 minutes)", vault.pairing.issue());
    }
    let app = emerald::api().with_state(vault);
    let listener = tokio::net::TcpListener::bind(a.listen).await?;
    // Hosting panels such as Pterodactyl wait for this line to mark the server as running.
    println!("Emerald server listening on {}", listener.local_addr()?);
    axum::serve(listener, app).await?;
    Ok(())
}
