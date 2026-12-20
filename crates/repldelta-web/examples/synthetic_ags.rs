use std::error::Error;
use std::io;
use std::path::PathBuf;

use repldelta_lti::ags::AgsClient;
use repldelta_lti::{Registration, RegistrationConfig};
use sqlx::PgPool;

#[path = "../src/ags_store.rs"]
mod ags_store;
#[path = "../src/synthetic_ags.rs"]
mod synthetic_ags;

struct Arguments {
    registration: PathBuf,
    private_key: PathBuf,
    key_id: String,
    subject: String,
    resource_link_id: String,
    read_results: bool,
}

impl Arguments {
    fn parse() -> io::Result<Self> {
        fn usage() -> io::Error {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "usage: synthetic_ags <registration.json> <tool-private-key.pem> <kid> \
                 <expected-subject> <expected-resource-link-id> [--read-results]",
            )
        }

        let mut args = std::env::args_os().skip(1);
        let registration = args.next().ok_or_else(usage)?.into();
        let private_key = args.next().ok_or_else(usage)?.into();
        let mut next_id = || {
            args.next()
                .and_then(|arg| arg.into_string().ok())
                .filter(|arg| !arg.trim().is_empty() && !arg.chars().any(char::is_control))
                .ok_or_else(usage)
        };
        let key_id = next_id()?;
        let subject = next_id()?;
        let resource_link_id = next_id()?;
        let read_results = match args.next() {
            None => false,
            Some(flag) if flag == "--read-results" => true,
            Some(_) => return Err(usage()),
        };
        if args.next().is_some() {
            return Err(usage());
        }
        Ok(Self {
            registration,
            private_key,
            key_id,
            subject,
            resource_link_id,
            read_results,
        })
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let args = Arguments::parse()?;
    let json = std::fs::read(args.registration)?;
    let config: RegistrationConfig = serde_json::from_slice(&json)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid registration JSON"))?;
    let registration = Registration::try_from(config)?;
    let database_url = std::env::var("DATABASE_URL")
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "DATABASE_URL is required"))?;
    let pool = PgPool::connect(&database_url)
        .await
        .map_err(|_| io::Error::other("unable to connect to the synthetic launch database"))?;
    let stored =
        ags_store::select_grant(&pool, &registration, &args.subject, &args.resource_link_id)
            .await?;
    let grant = registration.restore_ags_grant(
        registration.registration_scope(),
        &args.subject,
        &stored.lineitem,
        &stored.scopes,
    )?;
    let client = {
        let pem = std::fs::read(args.private_key)?;
        AgsClient::new(&registration, &args.key_id, &pem, &[])?
    };
    synthetic_ags::send(&client, &grant, args.read_results).await
}
