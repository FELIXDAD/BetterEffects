//! Exercise the real control pipe and memory transfer in another process.
use bae_aex_host::{
    general::{Answer, Question},
    ipc::{Reply, Request},
    service::Op,
};
use bae_aex_runner::general;
use bae_ipc::{read_message, shm::Shm, write_message};
use serde_json::Value;
use std::fs::File;
use std::process::{Command, Stdio};

#[test]
fn service_transfers_one_frame_and_hands_it_back() {
    const CHILD: &str = "BAE_TEST_SERVICE_PIPE";
    if let Some(output) = std::env::var_os(CHILD) {
        #[cfg(unix)]
        let mut input = {
            use std::os::fd::AsFd;
            File::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap())
        };
        #[cfg(windows)]
        let mut input = std::io::stdin();
        let mut line = general::turn();
        line.through(File::create(output).unwrap(), move || {
            general::read_request(&read_message(&mut input).unwrap()).ok()
        });
        line.works(true);
        drop(line);
        let (size, frame) = general::service(Op::Frame, "scene/5", Value::Null).unwrap();
        assert_eq!(size, 4);
        let mut frame = frame.unwrap();
        assert_eq!(&*frame, &[1, 2, 3, 4]);
        frame[2] = 9;
        assert_eq!(frame.submit(Value::Null).unwrap(), true);
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("calls");
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "service_transfers_one_frame_and_hands_it_back"])
        .env(CHILD, &output);
    #[cfg(unix)]
    let mut pipe = {
        use std::os::{fd::OwnedFd, unix::net::UnixStream};
        let (send, receive) = UnixStream::pair().unwrap();
        command.stdin(Stdio::from(OwnedFd::from(receive)));
        send
    };
    #[cfg(windows)]
    command.stdin(Stdio::piped());
    let mut child = command.spawn().unwrap();
    drop(command);
    #[cfg(windows)]
    let mut pipe = child.stdin.take().unwrap();
    let mut mem = Shm::create(4).unwrap();
    mem.map.copy_from_slice(&[1, 2, 3, 4]);
    write_message(
        &mut pipe,
        &Request::Answer(Answer::Service(0, Value::from(4), Some((7, mem.spec())))),
    )
    .unwrap();
    #[cfg(unix)]
    mem.send_fd(&pipe).unwrap();
    write_message(
        &mut pipe,
        &Request::Answer(Answer::Service(0, Value::Bool(true), None)),
    )
    .unwrap();
    drop(pipe);
    assert!(child.wait().unwrap().success());
    assert_eq!(&mem.map[..], &[1, 2, 9, 4]);
    let mut replies = File::open(output).unwrap();
    for op in [Op::Frame, Op::Submit(7)] {
        let reply = serde_json::from_slice::<Reply>(&read_message(&mut replies).unwrap()).unwrap();
        let Reply::Asks(Question::Service(call)) = reply else {
            panic!()
        };
        assert_eq!(call.op, op);
        assert_eq!(call.path, "scene/5");
    }
}
