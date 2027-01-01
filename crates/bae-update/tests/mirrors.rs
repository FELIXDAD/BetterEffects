//! Real system curl against loopback servers. Record the prefix before sending any reply.
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use bae_platform::download::{Progress, size};
use bae_update::{
    Go, Problem, Product, Version,
    fetch::{self, Control},
};

const LENGTH: usize = 400_000;
const LIMIT: Duration = Duration::from_secs(9);

fn package() -> Vec<u8> {
    (0..LENGTH).map(|i| (i * 13 + i / 131) as u8).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reply {
    Good,
    Handshake,
    Silent,
    Slow(usize),
    Cut,
    Stall,
    Missing,
    Wrong,
    NoRange,
    Late,
    Latest,
    Trickle,
    #[cfg(windows)]
    Revocation,
    #[cfg(windows)]
    Busy,
}

#[derive(Clone, Debug)]
struct Request {
    server: usize,
    when: Instant,
    offset: u64,
    prefix: u64,
}

type Log = Arc<Mutex<Vec<Request>>>;

fn serve(server: usize, reply: Reply, file: &Path, log: Log) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let scheme = if reply == Reply::Handshake {
        "https"
    } else {
        "http"
    };
    let url = format!("{scheme}://{}", listener.local_addr().unwrap());
    let file = file.to_owned();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (log, file) = (log.clone(), file.clone());
            thread::spawn(move || {
                let _ = answer(stream, server, reply, &file, &log);
            });
        }
    });
    url
}

fn answer(
    mut stream: TcpStream,
    server: usize,
    reply: Reply,
    file: &Path,
    log: &Log,
) -> io::Result<()> {
    let mut offset = 0;
    if reply != Reply::Handshake {
        for line in BufReader::new(stream.try_clone()?).lines() {
            let line = line?.to_ascii_lowercase();
            if line.is_empty() {
                break;
            }
            if let Some(value) = line.strip_prefix("range: bytes=") {
                offset = value.trim_end_matches('-').parse().unwrap();
            }
        }
    }
    log.lock().unwrap().push(Request {
        server,
        when: Instant::now(),
        offset,
        prefix: size(file),
    });
    let hang = || thread::sleep(Duration::from_secs(12));
    match reply {
        Reply::Handshake | Reply::Silent => {
            hang();
            return Ok(());
        }
        Reply::Missing => {
            return write!(stream, "HTTP/1.1 404 Missing\r\nContent-Length: 0\r\n\r\n");
        }
        Reply::Late => thread::sleep(Duration::from_secs(6)),
        Reply::Latest => {
            return write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\n0.2.17");
        }
        Reply::Trickle => {
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n")?;
            for _ in 0..100 {
                stream.write_all(b"abc")?;
                thread::sleep(Duration::from_millis(500));
            }
            return Ok(());
        }
        #[cfg(windows)]
        Reply::Busy => return write!(stream, "HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n"),
        #[cfg(windows)]
        Reply::Revocation => {
            use bae_platform::curl;
            if curl::without_answer(&curl::program()) != Some("ssl-no-revoke") {
                hang();
                return Ok(());
            }
            return write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\n0.2.17");
        }
        _ => {}
    }
    let from = if reply == Reply::NoRange {
        0
    } else {
        offset as usize
    };
    if from == 0 {
        write!(stream, "HTTP/1.1 200 OK\r\n")?;
    } else {
        write!(
            stream,
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{LENGTH}\r\n",
            LENGTH - 1
        )?;
    }
    let mut data = package();
    if reply == Reply::Wrong {
        data[LENGTH - 1] ^= 1;
    }
    let bytes = &data[from..];
    write!(
        stream,
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    )?;
    match reply {
        Reply::Stall if from == 0 => {
            stream.write_all(&bytes[..100_000])?;
            hang();
        }
        Reply::Cut => stream.write_all(&bytes[..100_000.min(bytes.len())])?,
        Reply::Slow(rate) => {
            for part in bytes.chunks(rate / 10) {
                stream.write_all(part)?;
                thread::sleep(Duration::from_millis(100));
            }
        }
        _ => stream.write_all(bytes)?,
    }
    Ok(())
}

fn sites(file: &Path, replies: [Reply; 2]) -> ([String; 2], Log) {
    let log = Log::default();
    let urls = std::array::from_fn(|i| serve(i, replies[i], file, log.clone()));
    (urls, log)
}

fn get(urls: &[String], file: &Path, go: &Go, at: &dyn Fn(Progress)) -> Result<usize, Problem> {
    fetch::verified(urls, file, LENGTH as u64, Control::Update(go), at, &|| {
        Ok(fs::read(file).unwrap() == package())
    })
}

fn check(replies: [Reply; 2], order: &[usize]) -> Vec<Request> {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("download.part");
    let (urls, log) = sites(&file, replies);
    let began = Instant::now();
    let result = get(&urls, &file, &Go::default(), &|_| {});
    let requests = log.lock().unwrap().clone();
    assert_eq!(
        requests.iter().map(|r| r.server).collect::<Vec<_>>(),
        order,
        "{replies:?}"
    );
    let mut last = began;
    for r in &requests {
        let delay = r.when - last;
        println!(
            "{replies:?} server {} after {delay:?}, range {}, file {}",
            r.server, r.offset, r.prefix
        );
        assert!(delay < LIMIT, "{replies:?} {delay:?}");
        assert_eq!(r.offset, r.prefix, "{replies:?}");
        last = r.when;
    }
    if replies == [Reply::Wrong; 2] {
        assert_eq!(result, Err(Problem::Damaged));
        assert!(!file.exists());
    } else {
        assert_eq!(result.unwrap(), *order.last().unwrap());
        assert!(fs::read(file).unwrap() == package());
    }
    requests
}

#[test]
fn normal_missing_corrupt_and_repeated_disconnects() {
    use Reply::*;
    check([Good, Good], &[0]);
    check([Missing, Good], &[0, 1]);
    check([Wrong, Good], &[0, 1]);
    check([Wrong, Wrong], &[0, 1]);
    let cut = check([Cut, Good], &[0, 1]);
    assert_eq!(cut[1].offset, 100_000);
    let cut = check([Cut, Cut], &[0, 1, 0, 1]);
    assert_eq!(
        cut.iter().map(|r| r.offset).collect::<Vec<_>>(),
        [0, 100_000, 200_000, 300_000]
    );
    let refused = check([Cut, NoRange], &[0, 1, 1]);
    assert_eq!((refused[1].offset, refused[2].offset), (100_000, 0));
}

#[test]
fn connect_timeout_includes_an_unfinished_tls_handshake() {
    let requests = check([Reply::Handshake, Reply::Good], &[0, 1]);
    let delay = requests[1].when - requests[0].when;
    assert!(
        (Duration::from_secs(2)..Duration::from_secs(5)).contains(&delay),
        "{delay:?}"
    );
}

#[test]
fn silent_or_stalled() {
    let silent = check([Reply::Silent, Reply::Good], &[0, 1]);
    assert!(silent[1].when - silent[0].when >= Duration::from_secs(4));
    let stalled = check([Reply::Stall, Reply::Good], &[0, 1]);
    assert!(stalled[1].offset > 0);
}

#[test]
fn both_servers_need_six_seconds_before_the_first_byte() {
    check([Reply::Late, Reply::Late], &[0, 1, 0, 1, 0]);
}

#[test]
fn compare_slow_servers_once_in_either_order() {
    use Reply::*;
    for (a, b, order) in [
        (30_000, 15_000, &[0, 1, 0][..]),
        (15_000, 30_000, &[0, 1][..]),
    ] {
        let requests = check([Slow(a), Slow(b)], order);
        assert!(requests[1].offset > 0);
    }
}

#[test]
fn slow_first_server_and_a_fast_second_server() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("download.part");
    let (urls, log) = sites(&file, [Reply::Slow(30_000), Reply::Good]);
    let start = Instant::now();
    let go = Go::default();
    assert_eq!(get(&urls, &file, &go, &|_| {}), Ok(1));
    let second = log.lock().unwrap()[1].clone();
    assert!(second.when - start < LIMIT);
    assert_eq!(second.offset, second.prefix);
    assert!(second.offset > 0 && fs::read(&file).unwrap() == package());
    // Another file, same servers, same process.
    let next = urls.map(|s| format!("{s}/next"));
    assert_eq!(get(&next, &dir.path().join("next"), &go, &|_| {}), Ok(1));
    assert_eq!(log.lock().unwrap().len(), 3);
}

#[test]
fn pause_and_cancel_keep_the_prefix_without_counting_as_failures() {
    for cancel in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("download.part");
        let (urls, log) = sites(&file, [Reply::Stall, Reply::Good]);
        let go = Arc::new(Go::default());
        let once = std::sync::Once::new();
        let result = get(&urls, &file, &go, &|p| {
            if p.bytes > 0 {
                once.call_once(|| {
                    if cancel {
                        go.stop(true);
                    } else {
                        go.hold(true);
                        let go = go.clone();
                        thread::spawn(move || {
                            thread::sleep(Duration::from_millis(350));
                            go.hold(false);
                        });
                    }
                });
            }
        });
        if cancel {
            assert_eq!(result, Err(Problem::Stopped));
            assert!(size(&file) > 0);
            go.stop(false);
            get(&urls, &file, &go, &|_| {}).unwrap();
        } else {
            result.unwrap();
        }
        let log = log.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[1].server, 0);
        assert!(log[1].offset > 0);
        assert_eq!(log[1].offset, log[1].prefix);
        assert!(fs::read(file).unwrap() == package());
    }
}

fn latest(replies: [Reply; 2], expected: &[usize]) {
    let dir = tempfile::tempdir().unwrap();
    let (urls, log) = sites(dir.path(), replies);
    let mut product = Product::bae("0.2.16");
    product.releases = urls.to_vec();
    let start = Instant::now();
    assert_eq!(
        bae_update::newest(&product, Path::new("bae")),
        Ok(Some(Version::new(0, 2, 17)))
    );
    let log = log.lock().unwrap();
    assert_eq!(log.iter().map(|r| r.server).collect::<Vec<_>>(), expected);
    let took = log[1].when - start;
    println!("{replies:?} switched after {took:?}");
    assert!(took < LIMIT);
}

#[test]
fn latest_does_not_retry_the_same_place_before_switching() {
    latest([Reply::Silent, Reply::Latest], &[0, 1]);
    latest([Reply::Trickle, Reply::Latest], &[0, 1]);
}

// Run alone to start with a fresh process-wide revocation policy.
#[cfg(windows)]
#[test]
fn windows_revocation_wait_then_unreachable_mirror_then_compatible_original() {
    use bae_platform::curl;
    assert_eq!(
        curl::without_answer(&curl::program()),
        Some("ssl-revoke-best-effort")
    );
    latest([Reply::Revocation, Reply::Busy], &[0, 1, 0]);
    assert_eq!(
        curl::without_answer(&curl::program()),
        Some("ssl-no-revoke")
    );
}
