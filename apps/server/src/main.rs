//! Command line of the server. Settings come from the environment, so no secret is in a file of
//! the program.
use bos_server::{Listener, Options, serve, tls};
use bos_storage_pg::Pg;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "BusinessOS server

  bos-server serve               run the server
  bos-server new-business        print a code that lets one new business onto this server
  bos-server set-password NAME   set a new password for a sign-in name; it is read from the input
  bos-server restored            tell all devices to compare again, after restoring the database

Settings (environment):
  BOS_DATABASE_URL    postgres://user:password@host/database (needed)
  BOS_LISTEN          address and port, 127.0.0.1:8787 when empty
  BOS_ADDRESS         address that devices use, such as https://192.168.1.5:8787, for the join code
  BOS_TLS_DIR         folder with cert.pem and key.pem; they are made when missing
  BOS_BEHIND_PROXY    1 when a web server in front of this one does the encryption
  BOS_MAX_BACKUP_MB   largest backup file of one device, 256 when empty

Without BOS_TLS_DIR and BOS_BEHIND_PROXY the server only listens on this computer.
";

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

async fn database() -> Outcome<Pg> {
    let url = setting("BOS_DATABASE_URL").ok_or("BOS_DATABASE_URL is not set")?;
    Ok(Pg::open(&url).await?)
}

fn certificate() -> Outcome<Option<tls::Certificate>> {
    let Some(dir) = setting("BOS_TLS_DIR") else {
        return Ok(None);
    };
    Ok(Some(tls::load_or_make(Path::new(&PathBuf::from(dir)))?))
}

async fn run() -> Outcome<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["serve"] => run_server().await?,
        ["new-business"] => {
            let code = database().await?.new_setup_code().await?;
            let pin = certificate()?.map_or(String::new(), |c| c.fingerprint);
            println!("Code for one new business, good for 7 days:\n");
            match setting("BOS_ADDRESS") {
                Some(address) => println!("BOS1|{}|{pin}|{code}", address.trim_end_matches('/')),
                None => println!("{code}"),
            }
        }
        ["set-password", login] => {
            print!("New password: ");
            std::io::stdout().flush()?;
            let mut password = String::new();
            std::io::stdin().lock().read_line(&mut password)?;
            database()
                .await?
                .set_password(login, password.trim_end_matches(['\r', '\n']))
                .await?;
            println!("Done.");
        }
        ["restored"] => {
            database().await?.restored().await?;
            println!("Done. Every device compares its data at its next sync.");
        }
        _ => print!("{HELP}"),
    }
    Ok(())
}

async fn run_server() -> Outcome<()> {
    let address = setting("BOS_LISTEN").unwrap_or("127.0.0.1:8787".into());
    let behind_proxy = setting("BOS_BEHIND_PROXY").is_some_and(|v| v == "1");
    let certificate = certificate()?;
    let local = address.starts_with("127.")
        || address.starts_with("localhost:")
        || address.starts_with("[::1]");
    if certificate.is_none() && !behind_proxy && !local {
        return Err(
            "passwords and bills would travel openly: set BOS_TLS_DIR or BOS_BEHIND_PROXY".into(),
        );
    }
    let pg = database().await?;
    let listener =
        Listener::bind(&address, certificate.as_ref().map(|c| c.acceptor.clone())).await?;
    println!("BusinessOS server listens on {}", listener.address());
    if let Some(c) = &certificate {
        println!("Certificate fingerprint (SHA-256): {}", c.fingerprint);
    }
    let mut options = Options {
        behind_proxy,
        certificate: certificate.map(|c| c.der),
        ..Options::default()
    };
    if let Some(mb) = setting("BOS_MAX_BACKUP_MB") {
        options.max_backup = mb
            .parse::<usize>()
            .map_err(|_| "BOS_MAX_BACKUP_MB is not a number")?
            << 20;
    }
    serve(pg, options, listener, stop()).await?;
    println!("Stopped.");
    Ok(())
}

async fn stop() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("signals can be caught");
        tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
    }
    #[cfg(not(unix))]
    let _ = ctrl_c.await;
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
