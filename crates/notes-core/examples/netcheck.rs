//! Diagnose connectivity of the iroh endpoint: DNS resolution, relay, published address.
use std::time::Duration;
use iroh::endpoint::presets;
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = tracing_subscriber::fmt().with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "warn".into())).try_init();
    let ep = iroh::Endpoint::builder(presets::N0).dns_resolver(notes_core::sync::dns_resolver()).bind().await?;
    let r = ep.dns_resolver()?;
    match r.lookup_ipv4_ipv6("dns.iroh.link", Duration::from_secs(5)).await {
        Ok(it) => println!("resolved: {:?}", it.collect::<Vec<_>>()),
        Err(e) => println!("resolve error: {e:#}"),
    }
    let online = tokio::time::timeout(Duration::from_secs(15), ep.online()).await.is_ok();
    println!("online={online} addr={:?}", ep.addr());
    Ok(())
}
