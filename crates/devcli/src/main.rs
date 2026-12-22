//! Developer command line for the client.
//!
//! The access token is read from the `NORD_TOKEN` environment variable and is
//! never printed. Generated configurations hide the private key unless the
//! output goes to a file (`--out`) or `--reveal` is given explicitly.

mod fixtures;
#[cfg(any(windows, unix))]
mod svc;

use std::net::IpAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use app_core::catalog::Catalog;
use app_core::conf::{DnsChoice, TunnelSpec};
use app_core::model::Server;
use app_core::{AccessToken, ApiClient, RecommendFilter};
use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "devcli",
    version,
    about = "Developer tools of the unofficial NordLynx client"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List countries and cities that have WireGuard servers.
    ListCountries {
        /// Print the full catalog as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Recommend servers (NordVPN ranking, or least loaded with --local).
    Recommend(RecommendArgs),
    /// Generate the WireGuard configuration for a server (needs `NORD_TOKEN`).
    GenConf(GenConfArgs),
    /// Show the public IP as seen by NordVPN and whether it is protected.
    Insights,
    /// Write sanitized API fixtures for the test suite.
    CaptureFixtures {
        #[arg(long, default_value = "tests/fixtures/api")]
        out: PathBuf,
    },
    /// Drive the manager service (named pipe on Windows, Unix socket on Linux).
    #[cfg(any(windows, unix))]
    Svc(svc::SvcArgs),
}

#[derive(Args)]
struct RecommendArgs {
    /// Country code or name (FR, France, ...).
    #[arg(long)]
    country: Option<String>,
    /// City name, within --country.
    #[arg(long, requires = "country")]
    city: Option<String>,
    /// Only P2P servers.
    #[arg(long)]
    p2p: bool,
    #[arg(long, default_value_t = 5)]
    limit: u32,
    /// Rank locally by load instead of asking the API.
    #[arg(long)]
    local: bool,
}

#[derive(Args)]
struct ServerChoice {
    /// Server short name or hostname (fr1282, fr1282.nordvpn.com).
    #[arg(long, conflicts_with = "country")]
    server: Option<String>,
    /// Country code or name: uses the top recommendation.
    #[arg(long)]
    country: Option<String>,
    #[arg(long, requires = "country")]
    city: Option<String>,
}

#[derive(Args)]
struct GenConfArgs {
    #[command(flatten)]
    choice: ServerChoice,
    /// Split routes instead of /0 (disables WireGuard's built-in kill switch).
    #[arg(long)]
    no_kill_switch: bool,
    /// Custom DNS server (repeat up to twice). Defaults to NordVPN DNS.
    #[arg(long = "dns")]
    dns: Vec<IpAddr>,
    /// Write the full configuration to this file (it contains the private key).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Print the private key on stdout. Avoid: terminals keep history.
    #[arg(long)]
    reveal: bool,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli.command).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            let mut source = e.source();
            while let Some(s) = source {
                eprintln!("  caused by: {s}");
                source = s.source();
            }
            ExitCode::FAILURE
        }
    }
}

type BoxError = Box<dyn std::error::Error + Send + Sync>;

async fn run(command: Command) -> Result<(), BoxError> {
    let api = ApiClient::new()?;
    match command {
        Command::ListCountries { json } => list_countries(&api, json).await,
        Command::Recommend(args) => recommend(&api, args).await,
        Command::GenConf(args) => gen_conf(&api, args).await,
        Command::Insights => {
            let i = api.ip_insights().await?;
            println!(
                "{}  {} {}  ({})  protected: {}",
                i.ip,
                i.city.as_deref().unwrap_or("?"),
                i.country_code.as_deref().unwrap_or("?"),
                i.isp.as_deref().unwrap_or("?"),
                i.protected
            );
            Ok(())
        }
        Command::CaptureFixtures { out } => fixtures::capture(&out).await,
        #[cfg(any(windows, unix))]
        Command::Svc(args) => svc::run(&api, args).await,
    }
}

async fn load_catalog(api: &ApiClient) -> Result<Catalog, BoxError> {
    let (countries, servers) = tokio::try_join!(api.countries(), api.wireguard_servers())?;
    if !servers.skipped.is_empty() {
        eprintln!(
            "note: {} servers skipped (specialty or incomplete)",
            servers.skipped.len()
        );
    }
    Ok(Catalog::build(countries, servers.servers))
}

async fn list_countries(api: &ApiClient, json: bool) -> Result<(), BoxError> {
    let catalog = load_catalog(api).await?;
    if json {
        println!("{}", serde_json::to_string_pretty(&catalog.countries)?);
        return Ok(());
    }
    for c in &catalog.countries {
        println!("{:<3} {:<28} {:>5} servers", c.code, c.name, c.server_count);
        for city in &c.cities {
            let load = city
                .average_load
                .map_or_else(|| "-".into(), |l| format!("{l}%"));
            let tags = [(city.has_p2p, "p2p"), (city.virtual_location, "virtual")]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, t)| *t)
                .collect::<Vec<_>>()
                .join(",");
            println!(
                "      {:<24} {:>5}  load {:>4}  {tags}",
                city.name, city.server_count, load
            );
        }
    }
    println!(
        "\n{} countries, {} servers",
        catalog.countries.len(),
        catalog.servers.len()
    );
    Ok(())
}

async fn recommend(api: &ApiClient, args: RecommendArgs) -> Result<(), BoxError> {
    let servers = if args.local || args.country.is_some() {
        let catalog = load_catalog(api).await?;
        let country = match &args.country {
            Some(q) => Some(
                catalog
                    .find_country(q)
                    .ok_or_else(|| format!("unknown country: {q}"))?,
            ),
            None => None,
        };
        let city = match (&args.city, country) {
            (Some(q), Some(c)) => Some(
                catalog
                    .find_city(c, q)
                    .ok_or_else(|| format!("unknown city: {q}"))?,
            ),
            _ => None,
        };
        if args.local {
            catalog
                .least_loaded(
                    country.map(|c| c.code.as_str()),
                    city.map(|c| c.id),
                    args.p2p,
                    args.limit as usize,
                )
                .into_iter()
                .cloned()
                .collect()
        } else {
            api.recommendations(&RecommendFilter {
                country_id: country.map(|c| c.id),
                city_id: city.map(|c| c.id),
                p2p: args.p2p,
                limit: args.limit,
            })
            .await?
        }
    } else {
        api.recommendations(&RecommendFilter {
            p2p: args.p2p,
            limit: args.limit,
            ..RecommendFilter::default()
        })
        .await?
    };
    if servers.is_empty() {
        return Err("no server matches".into());
    }
    for s in &servers {
        print_server(s);
    }
    Ok(())
}

fn print_server(s: &Server) {
    println!(
        "{:<10} {:<20} {:<16} load {:>3}%  {:<14} v{}{}{}",
        s.short_name(),
        s.city_name.as_deref().unwrap_or("?"),
        s.station,
        s.load,
        s.country_code.as_deref().unwrap_or("?"),
        s.version.as_deref().unwrap_or("?"),
        if s.p2p { "  p2p" } else { "" },
        if s.virtual_location { "  virtual" } else { "" },
    );
}

fn token_from_env() -> Result<AccessToken, BoxError> {
    let raw =
        zeroize::Zeroizing::new(std::env::var("NORD_TOKEN").map_err(|_| "NORD_TOKEN is not set")?);
    Ok(AccessToken::parse(&raw)?)
}

/// A server by name, or the top recommendation for a country, city or overall.
async fn select_server(api: &ApiClient, choice: &ServerChoice) -> Result<Server, BoxError> {
    if let Some(name) = &choice.server {
        let catalog = load_catalog(api).await?;
        return Ok(catalog
            .find_server(name)
            .cloned()
            .ok_or_else(|| format!("unknown or unusable server: {name}"))?);
    }
    let mut filter = RecommendFilter {
        limit: 1,
        ..RecommendFilter::default()
    };
    if let Some(q) = &choice.country {
        let catalog = load_catalog(api).await?;
        let c = catalog
            .find_country(q)
            .ok_or_else(|| format!("unknown country: {q}"))?;
        filter.country_id = Some(c.id);
        if let Some(city) = &choice.city {
            filter.city_id = Some(
                catalog
                    .find_city(c, city)
                    .ok_or_else(|| format!("unknown city: {city}"))?
                    .id,
            );
        }
    }
    Ok(api
        .recommendations(&filter)
        .await?
        .into_iter()
        .next()
        .ok_or("no recommended server")?)
}

async fn gen_conf(api: &ApiClient, args: GenConfArgs) -> Result<(), BoxError> {
    let token = token_from_env()?;

    let server = select_server(api, &args.choice).await?;
    let private_key = api.credentials(&token).await?;
    let spec = TunnelSpec {
        private_key,
        peer_public_key: server.public_key,
        endpoint: server.station,
        dns: if args.dns.is_empty() {
            DnsChoice::Nord
        } else {
            DnsChoice::Custom(args.dns.clone())
        },
        kill_switch: !args.no_kill_switch,
        allow_lan: false,
    };
    let rendered = spec.render()?;
    eprintln!(
        "# {} ({}), load {}%",
        server.hostname, server.name, server.load
    );

    if let Some(path) = &args.out {
        std::fs::write(path, rendered.expose())?;
        eprintln!(
            "written to {} (contains the private key: delete it after use)",
            path.display()
        );
    } else if args.reveal {
        print!("{}", rendered.expose());
    } else {
        for line in rendered.expose().lines() {
            if line.starts_with("PrivateKey") {
                println!("PrivateKey = (hidden: use --out FILE or --reveal)");
            } else {
                println!("{line}");
            }
        }
    }
    Ok(())
}
