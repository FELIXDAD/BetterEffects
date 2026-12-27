//! Where a running BAE tells agents how to reach it (`bae mcp --attach`).

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// File in the state folder that says where the endpoint is.
pub const ENDPOINT_FILE: &str = "mcp-endpoint.json";

/// The contents of [`ENDPOINT_FILE`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EndpointFile {
    pub url: String,
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

/// Read the endpoint file of a running BAE.
pub fn read_endpoint_file(state_dir: &Path) -> io::Result<EndpointFile> {
    let bytes = std::fs::read(state_dir.join(ENDPOINT_FILE))?;
    bae_model::read_json(&bytes).map_err(io::Error::other)
}
