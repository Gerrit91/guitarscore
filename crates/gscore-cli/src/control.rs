//! `control` and `mcp`: talking to a running app's automation channel (M26).
//!
//! `control` sends one method and prints its result; `mcp` runs a Model Context Protocol
//! server on stdin/stdout whose tools are those methods. Both find the app through its
//! connection file (next to the settings file) unless `--addr`/`--token` say otherwise.

mod mcp;

use std::net::SocketAddr;
use std::path::Path;

use gscore_automation::Client;
use serde_json::Value;

use crate::CliError;

/// Where the app's channel is: explicit address and token, or its connection file.
pub(crate) struct Target<'a> {
    /// `--addr`; `None` to read the connection file.
    pub(crate) addr: Option<&'a str>,
    /// `--token`; `None` to read the connection file.
    pub(crate) token: Option<&'a str>,
    /// `--connection`; `None` for the default file next to the settings.
    pub(crate) connection: Option<&'a Path>,
}

impl Target<'_> {
    /// Connects to the app, using the explicit address when both parts are given and the
    /// connection file otherwise.
    pub(super) fn connect(&self) -> Result<Client, CliError> {
        match (self.addr, self.token) {
            (Some(addr), Some(token)) => {
                let addr: SocketAddr = addr.parse().map_err(|e| {
                    CliError::Usage(format!(
                        "--addr is not an address such as 127.0.0.1:4317: {e}\n"
                    ))
                })?;
                Client::connect(addr, token).map_err(CliError::Failed)
            }
            (None, None) => {
                let path = self
                    .connection
                    .map(Path::to_path_buf)
                    .or_else(gscore_session::default_control_path)
                    .ok_or_else(|| {
                        CliError::Failed(
                            "no connection file: pass --addr and --token, or start the app \
                             with --control\n"
                                .to_owned(),
                        )
                    })?;
                let connection = gscore_automation::connection::read(&path).map_err(|e| {
                    CliError::Failed(format!(
                        "{e}. Start the app with --control (a development build) first.\n"
                    ))
                })?;
                Client::from_connection(&connection).map_err(CliError::Failed)
            }
            _ => Err(CliError::Usage(
                "give --addr and --token together, or neither (the connection file is used)\n"
                    .to_owned(),
            )),
        }
    }
}

/// Sends one request and prints its result as JSON.
pub(crate) fn run(method: &str, params: &str, target: &Target<'_>) -> Result<String, CliError> {
    let params: Value = serde_json::from_str(params)
        .map_err(|e| CliError::Usage(format!("--params is not a JSON object: {e}\n")))?;
    if !params.is_object() {
        return Err(CliError::Usage(
            "--params must be a JSON object, such as '{\"measure\": 11}'\n".to_owned(),
        ));
    }
    let mut client = target.connect()?;
    let result = client.call(method, params).map_err(CliError::Failed)?;
    let text = serde_json::to_string_pretty(&result).unwrap_or_else(|_| "null".to_owned());
    Ok(format!("{text}\n"))
}

/// Runs the MCP server until stdin closes.
pub(crate) fn mcp(target: &Target<'_>) -> Result<String, CliError> {
    mcp::serve(target)
}
