//! Linux packages use this entry point. Desktop builds with AE use the same
//! engine inside bae-aex-runner --ofx, with the shared wire codec.
use bae_ipc::{protocol_output, read_message, write_message};
use bae_ofx_host::Reply;
use bae_ofx_runner::State;
use std::io;

fn main() -> io::Result<()> {
    let mut output = protocol_output()?;
    // A buffered reader would swallow the SCM_RIGHTS marker after the request.
    #[cfg(unix)]
    let mut input = {
        use std::os::fd::AsFd;
        std::fs::File::from(io::stdin().as_fd().try_clone_to_owned()?)
    };
    #[cfg(windows)]
    let mut input = io::stdin().lock();
    let mut state = State::default();
    while let Ok(bytes) = read_message(&mut input) {
        let q = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        let reply = state.serve(q).unwrap_or_else(Reply::Failed);
        write_message(&mut output, &reply)?;
    }
    Ok(())
}
