//! The League client's local API, reachable only while the client is open.

use std::io::Read;
use std::num::NonZeroU16;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use serde::de::DeserializeOwned;

struct LcuCreds {
    port: NonZeroU16,
    password: String,
}

const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_RESPONSE_BYTES: u64 = 1_048_576;

fn parse_port(value: &str) -> Option<NonZeroU16> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse::<u16>().ok().and_then(NonZeroU16::new)
}

fn extract_arg<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace()
        .find_map(|token| token.strip_prefix(key))
}

/// Each candidate must provide a complete, valid pair on the same process line.
fn parse_creds(stdout: &str) -> Result<Option<LcuCreds>, String> {
    let mut saw_client = false;
    for line in stdout.lines() {
        // The executable path may contain spaces; match its final component,
        // not helper names such as LeagueClientUx Helper.
        let executable = line.split(" --").next().unwrap_or("").trim();
        if executable.rsplit('/').next() != Some("LeagueClientUx") {
            continue;
        }
        saw_client = true;
        let port = extract_arg(line, "--app-port=").and_then(parse_port);
        let password = extract_arg(line, "--remoting-auth-token=").filter(|s| !s.is_empty());
        if let (Some(port), Some(password)) = (port, password) {
            return Ok(Some(LcuCreds {
                port,
                password: password.to_owned(),
            }));
        }
    }
    if saw_client {
        Err("Unable to read LCU connection details".to_owned())
    } else {
        Ok(None)
    }
}

fn discover_creds() -> Result<Option<LcuCreds>, String> {
    let output = Command::new("/bin/ps")
        .args(["-ww", "-A", "-o", "command="])
        .output()
        .map_err(|_| "Unable to discover League client".to_owned())?;
    if !output.status.success() {
        return Err("Unable to discover League client".to_owned());
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| "Unable to read League client process information".to_owned())?;
    parse_creds(stdout)
}

fn lcu_agent() -> Result<ureq::Agent, String> {
    // Only this loopback-only agent accepts the client's self-signed certificate.
    let connector = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .build()
        .map_err(|_| "Unable to initialize LCU TLS".to_owned())?;
    Ok(ureq::AgentBuilder::new()
        .redirects(0)
        .try_proxy_from_env(false)
        .timeout(REQUEST_TIMEOUT)
        .timeout_connect(REQUEST_TIMEOUT)
        .timeout_read(REQUEST_TIMEOUT)
        .timeout_write(REQUEST_TIMEOUT)
        .tls_connector(Arc::new(connector))
        .build())
}

fn lcu_get(agent: &ureq::Agent, creds: &LcuCreds, path: &str) -> Result<Option<String>, String> {
    let url = format!("https://127.0.0.1:{}{path}", creds.port);
    let authorization = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("riot:{}", creds.password))
    );
    let response = match agent.get(&url).set("Authorization", &authorization).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(ureq::Error::Status(code, _)) => return Err(format!("LCU returned HTTP {code}")),
        // Never expose transport details, URLs, response bodies, or credentials.
        Err(ureq::Error::Transport(_)) => return Err("LCU request failed".to_owned()),
    };
    // With redirects disabled, ureq returns 3xx responses without following them.
    if !(200..300).contains(&response.status()) {
        return Err(format!("LCU returned HTTP {}", response.status()));
    }
    let mut body = String::new();
    response
        .into_reader()
        .take(MAX_RESPONSE_BYTES + 1)
        .read_to_string(&mut body)
        .map_err(|_| "Unable to read LCU response".to_owned())?;
    if body.len() as u64 > MAX_RESPONSE_BYTES {
        return Err("LCU response is too large".to_owned());
    }
    Ok(Some(body))
}

/// A connection to the running client. Its port and password change when the
/// client restarts, so drop it and connect again after any failed request.
pub struct Client {
    creds: LcuCreds,
    agent: ureq::Agent,
}

impl Client {
    /// None when the client isn't running.
    pub fn connect() -> Result<Option<Self>, String> {
        let Some(creds) = discover_creds()? else {
            return Ok(None);
        };
        Ok(Some(Self { creds, agent: lcu_agent()? }))
    }

    /// The response body, or None for a 404.
    pub fn get(&self, path: &str) -> Result<Option<String>, String> {
        lcu_get(&self.agent, &self.creds, path)
    }
}

pub fn parse_json<T: DeserializeOwned>(body: &str) -> Result<T, String> {
    serde_json::from_str(body).map_err(|_| "Invalid LCU response".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_must_be_nonzero_u16_decimal() {
        for value in ["", "0", "65536", "-1", "+80", "80x", " 80", "80/path"] {
            assert!(parse_port(value).is_none(), "accepted {value}");
        }
        for (value, expected) in [("1", 1), ("54321", 54321), ("65535", 65535)] {
            assert_eq!(parse_port(value).map(NonZeroU16::get), Some(expected));
        }
    }

    #[test]
    fn credentials_are_never_mixed_across_lines() {
        let fixture =
            "LeagueClientUx --app-port=1234\nLeagueClientUx --remoting-auth-token=fixture-token";
        assert!(parse_creds(fixture).is_err());
        let complete = format!(
            "{fixture}\nLeagueClientUx --app-port=5678 --remoting-auth-token=complete-token"
        );
        let creds = parse_creds(&complete).unwrap().unwrap();
        assert_eq!(creds.port.get(), 5678);
        assert_eq!(creds.password, "complete-token");
    }

    #[test]
    fn invalid_credentials_return_sanitized_errors() {
        for args in [
            "--app-port=0 --remoting-auth-token=secret",
            "--app-port=65536 --remoting-auth-token=secret",
            "--app-port=1234 --remoting-auth-token=",
        ] {
            let result = parse_creds(&format!("LeagueClientUx {args}"));
            assert_eq!(
                result.err().as_deref(),
                Some("Unable to read LCU connection details")
            );
        }
    }

    #[test]
    fn absent_client_and_helpers_return_none() {
        for fixture in [
            "",
            "/bin/other --app-port=1234 --remoting-auth-token=fixture",
            "LeagueClientUx Helper --app-port=1234 --remoting-auth-token=fixture",
        ] {
            assert!(parse_creds(fixture).unwrap().is_none());
        }
    }

    #[test]
    fn executable_path_with_spaces_and_argument_order_are_supported() {
        let fixture = "/Applications/League of Legends.app/Contents/MacOS/LeagueClientUx --remoting-auth-token=fixture --app-port=1234";
        let creds = parse_creds(fixture).unwrap().unwrap();
        assert_eq!(creds.port.get(), 1234);
        assert_eq!(creds.password, "fixture");
    }
}
