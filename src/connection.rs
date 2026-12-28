//! Connection strings, parsed the way node-postgres does.
//!
//! Accepted forms: `postgres://…` URLs, `socket:/dir?db=name`, `/dir name`,
//! and a bare database name.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::pin::Pin;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use native_tls::{Certificate, Identity, TlsConnector, TlsConnectorBuilder};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use postgres::config::SslMode;
use postgres::{Client, Socket};
use postgres_native_tls::TlsStream;
use tokio_postgres::tls::{MakeTlsConnect, TlsConnect};
use url::Url;

const ENCODED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

#[derive(Default)]
pub struct ConnectionInfo {
    pub user: Option<String>,
    password: Option<String>,
    host: Option<String>,
    port: Option<u16>,
    pub database: Option<String>,
    params: BTreeMap<String, String>,
}

fn decode(text: &str) -> Result<Option<String>> {
    let text = percent_decode_str(text)
        .decode_utf8()
        .context("Connection string contains invalid UTF-8")?;
    Ok((!text.is_empty()).then(|| text.into_owned()))
}

fn has_scheme(text: &str) -> bool {
    text.contains("://") || text.starts_with("socket:")
}

/// Never includes the string itself in errors: it may hold a password.
pub fn parse(text: &str) -> Result<ConnectionInfo> {
    if text.starts_with('/') {
        let (dir, database) = text.split_once(' ').unwrap_or((text, ""));
        return Ok(ConnectionInfo {
            host: Some(dir.into()),
            database: (!database.is_empty()).then(|| database.into()),
            ..Default::default()
        });
    }
    if !has_scheme(text) {
        return Ok(ConnectionInfo {
            database: decode(text)?,
            ..Default::default()
        });
    }

    // `user:pass@/db` has no host, which the URL standard does not allow.
    let (url, no_host) = match Url::parse(text) {
        Ok(url) => (url, false),
        Err(_) => (
            Url::parse(&text.replacen("@/", "@localhost/", 1))
                .context("Invalid connection string")?,
            true,
        ),
    };
    let mut params: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
    let user = params.remove("user").or(decode(url.username())?);
    let password = params
        .remove("password")
        .or(decode(url.password().unwrap_or(""))?);

    match url.scheme() {
        "postgres" | "postgresql" => {}
        "socket" => {
            return Ok(ConnectionInfo {
                user,
                password,
                host: decode(url.path())?,
                port: None,
                database: params.remove("db"),
                params,
            });
        }
        other => bail!("Unsupported connection string scheme '{other}'"),
    }

    let host = if no_host {
        None
    } else {
        decode(url.host_str().unwrap_or(""))?.map(|host| host.trim_matches(['[', ']']).to_string())
    };
    let port = match params.remove("port") {
        Some(port) => Some(port.parse().context("Invalid port in connection string")?),
        None => url.port(),
    };
    Ok(ConnectionInfo {
        user,
        password,
        host: params.remove("host").or(host),
        port,
        database: decode(url.path().trim_start_matches('/'))?,
        params,
    })
}

/// Points `connection_string` at another database on the same server.
pub fn with_database(connection_string: &str, database: &str) -> String {
    let encoded = utf8_percent_encode(database, ENCODED);
    if let Some(rest) = connection_string.strip_prefix("socket:") {
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let others = query
            .split('&')
            .filter(|pair| !pair.is_empty() && !pair.starts_with("db="))
            .map(|pair| format!("&{pair}"))
            .collect::<String>();
        format!("socket:{path}?db={encoded}{others}")
    } else if let Some((scheme, rest)) = connection_string.split_once("://") {
        let authority = &rest[..rest.find(['/', '?']).unwrap_or(rest.len())];
        let query = rest.find('?').map_or("", |start| &rest[start..]);
        format!("{scheme}://{authority}/{encoded}{query}")
    } else if connection_string.starts_with('/') {
        let dir = connection_string.split(' ').next().unwrap_or_default();
        format!("{dir} {database}")
    } else {
        encoded.to_string()
    }
}

fn env_var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

impl ConnectionInfo {
    /// Opens a connection, using the usual `PG*` variables for missing parts.
    pub fn connect(&self) -> Result<Client> {
        let mut config = postgres::Config::new();
        let host = self.host.clone().or_else(|| env_var("PGHOST"));
        config.host(host.as_deref().unwrap_or("localhost"));

        let port = match self.port {
            Some(port) => Some(port),
            None => env_var("PGPORT")
                .map(|port| port.parse().context("Invalid PGPORT"))
                .transpose()?,
        };
        config.port(port.unwrap_or(5432));

        let user = self
            .user
            .clone()
            .or_else(|| env_var("PGUSER"))
            .or_else(|| env_var("USER"))
            .or_else(|| env_var("USERNAME"))
            .context("Could not determine the PostgreSQL user to connect as")?;
        config.user(&user);
        if let Some(password) = self.password.clone().or_else(|| env_var("PGPASSWORD")) {
            config.password(password);
        }
        config.dbname(self.database.as_deref().unwrap_or(&user));
        config.application_name(
            self.params
                .get("application_name")
                .map_or("pgmigrate", String::as_str),
        );
        if let Some(options) = self.params.get("options") {
            config.options(options);
        }

        let tls = self.tls(&mut config)?;
        config
            .connect(tls)
            .context("Failed to connect to PostgreSQL")
    }

    /// As in node-postgres, `require` and `verify-ca` verify the certificate
    /// fully unless `uselibpqcompat=true`. With no setting, TLS is used
    /// opportunistically.
    fn tls(&self, config: &mut postgres::Config) -> Result<LazyTls> {
        let param = |name: &str| self.params.get(name).map(String::as_str);
        let env_mode = env_var("PGSSLMODE");
        let mode = param("sslmode")
            .or(match param("ssl") {
                Some("true" | "1") => Some("verify-full"),
                Some("false" | "0") => Some("disable"),
                _ => None,
            })
            .or(env_mode.as_deref())
            .unwrap_or("prefer");
        let libpq = param("uselibpqcompat") == Some("true");
        let root_cert = param("sslrootcert");

        let (ssl_mode, verify_cert, verify_host) = match mode {
            "disable" => (SslMode::Disable, true, true),
            "allow" | "prefer" => (SslMode::Prefer, false, false),
            "no-verify" => (SslMode::Require, false, false),
            "require" if libpq => (SslMode::Require, root_cert.is_some(), false),
            "verify-ca" if libpq => (SslMode::Require, true, false),
            "require" | "verify-ca" | "verify-full" => (SslMode::Require, true, true),
            other => bail!("Unsupported sslmode '{other}'"),
        };
        config.ssl_mode(ssl_mode);

        let mut builder = TlsConnector::builder();
        builder
            .danger_accept_invalid_certs(!verify_cert)
            .danger_accept_invalid_hostnames(!verify_host);
        let read = |path: &str| fs::read(path).with_context(|| format!("Failed to read '{path}'"));
        if let Some(path) = root_cert {
            builder.add_root_certificate(Certificate::from_pem(&read(path)?)?);
        }
        if let (Some(cert), Some(key)) = (param("sslcert"), param("sslkey")) {
            builder.identity(Identity::from_pkcs8(&read(cert)?, &read(key)?)?);
        }
        Ok(LazyTls {
            builder: Arc::new(builder),
            domain: String::new(),
        })
    }
}

/// Builds the TLS connector once the server has accepted to use TLS.
///
/// Building it loads the certificates of the system, which takes much longer
/// than connecting to a nearby server.
#[derive(Clone)]
struct LazyTls {
    builder: Arc<TlsConnectorBuilder>,
    domain: String,
}

impl MakeTlsConnect<Socket> for LazyTls {
    type Stream = TlsStream<Socket>;
    type TlsConnect = Self;
    type Error = native_tls::Error;

    fn make_tls_connect(&mut self, domain: &str) -> Result<Self, native_tls::Error> {
        Ok(Self {
            builder: self.builder.clone(),
            domain: domain.into(),
        })
    }
}

impl TlsConnect<Socket> for LazyTls {
    type Stream = TlsStream<Socket>;
    type Error = native_tls::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Stream, Self::Error>> + Send>>;

    fn connect(self, socket: Socket) -> Self::Future {
        Box::pin(async move {
            let connector = self.builder.build()?;
            postgres_native_tls::TlsConnector::new(connector, &self.domain)
                .connect(socket)
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(text: &str) -> [Option<String>; 4] {
        let info = parse(text).unwrap();
        [info.user, info.password, info.host, info.database]
    }

    fn some(values: [&str; 4]) -> [Option<String>; 4] {
        values.map(|value| (!value.is_empty()).then(|| value.to_string()))
    }

    #[test]
    fn parses_every_form() {
        for (text, expected) in [
            (
                "postgres://me:p%40ss@db.test:1/app",
                ["me", "p@ss", "db.test", "app"],
            ),
            ("postgresql:///app", ["", "", "", "app"]),
            ("postgres://me:pw@/app", ["me", "pw", "", "app"]),
            (
                "postgres:///app?host=/run/pg&user=me",
                ["me", "", "/run/pg", "app"],
            ),
            ("postgres://%2Frun%2Fpg/app", ["", "", "/run/pg", "app"]),
            ("postgres://[::1]/app", ["", "", "::1", "app"]),
            ("socket:/run/pg?db=app", ["", "", "/run/pg", "app"]),
            ("/run/pg app", ["", "", "/run/pg", "app"]),
            ("template1", ["", "", "", "template1"]),
        ] {
            assert_eq!(parts(text), some(expected), "{text}");
        }
        assert_eq!(parse("postgres://h:5433/app").unwrap().port, Some(5433));
    }

    #[test]
    fn errors_do_not_leak_the_password() {
        let error = parse("postgres://me:s3cret@host:notaport/db")
            .err()
            .unwrap();
        assert!(!format!("{error:?}").contains("s3cret"));
    }

    #[test]
    fn replaces_the_database() {
        for (text, expected) in [
            (
                "postgres://a:b@h/postgres?ssl=1",
                "postgres://a:b@h/my%20db?ssl=1",
            ),
            ("postgres://h", "postgres://h/my%20db"),
            (
                "socket:/run?db=x&encoding=utf8",
                "socket:/run?db=my%20db&encoding=utf8",
            ),
            ("/run/pg x", "/run/pg my db"),
            ("template1", "my%20db"),
        ] {
            let replaced = with_database(text, "my db");
            assert_eq!(replaced, expected);
            assert_eq!(parse(&replaced).unwrap().database.unwrap(), "my db");
        }
    }
}
