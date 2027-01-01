//! The system's curl, which fetches for BAE: nothing is linked for it.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The proxy the user set for the whole system, which curl does not look at. (One in the
/// environment it does, and that goes first.)
pub fn system_proxy() -> Option<String> {
    let set = ["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"];
    if set.iter().any(|name| std::env::var_os(name).is_some()) {
        return None;
    }
    #[cfg(windows)]
    {
        const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
        let on = crate::registry::user_number(KEY, "ProxyEnable") == Some(1);
        proxy_of_windows(&crate::registry::user_text(KEY, "ProxyServer").filter(|_| on)?)
    }
    #[cfg(target_os = "macos")]
    {
        let said = Command::new("/usr/sbin/scutil")
            .arg("--proxy")
            .output()
            .ok()?;
        proxy_of_mac(&String::from_utf8_lossy(&said.stdout))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    None
}

/// `127.0.0.1:7890`, or `http=a:1;https=b:2;socks=c:3`.
#[cfg_attr(not(windows), allow(dead_code))]
fn proxy_of_windows(setting: &str) -> Option<String> {
    let setting = setting.trim();
    if !setting.contains('=') {
        return (!setting.is_empty()).then(|| setting.to_owned());
    }
    let of = |name: &str| setting.split(';').find_map(|p| p.trim().strip_prefix(name));
    of("https=")
        .map(str::to_owned)
        .or_else(|| Some(format!("socks5h://{}", of("socks=")?)))
}

/// `scutil --proxy`: lines `HTTPSEnable : 1`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn proxy_of_mac(said: &str) -> Option<String> {
    let value = |name: &str| {
        said.lines().find_map(|line| {
            let (key, value) = line.split_once(" : ")?;
            (key.trim() == name).then(|| value.trim())
        })
    };
    let of = |kind: &str| {
        (value(&format!("{kind}Enable")) == Some("1"))
            .then(|| {
                let (host, port) = (
                    value(&format!("{kind}Proxy"))?,
                    value(&format!("{kind}Port"))?,
                );
                Some(match host.contains(':') {
                    true => format!("[{host}]:{port}"),
                    false => format!("{host}:{port}"),
                })
            })
            .flatten()
    };
    of("HTTPS").or_else(|| Some(format!("socks5h://{}", of("SOCKS")?)))
}

/// Where it is, by its whole path: no other program of that name is started.
pub fn program() -> PathBuf {
    if cfg!(windows) {
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        Path::new(&system).join(r"System32\curl.exe")
    } else {
        "/usr/bin/curl".into()
    }
}

/// Whoever knows about certificates is out of reach without saying so: nobody is asked any more, for as
/// long as this program runs. Windows waits for each, for every request, and no limit of curl's ends that.
static NOBODY: AtomicBool = AtomicBool::new(false);

/// How long that may take, once.
const ENOUGH: Duration = Duration::from_secs(6);

/// Whether a curl that was started at `since` with [`without_answer`]'s option, and has brought
/// nothing, is to be stopped and started anew: with the option there is then, it asks nobody.
pub fn waits_in_vain(since: Instant) -> bool {
    cfg!(windows) && since.elapsed() > ENOUGH && !NOBODY.swap(true, Ordering::Relaxed)
}

/// Whether new requests already use the fallback for an unreachable revocation service.
pub fn compatibility() -> bool {
    NOBODY.load(Ordering::Relaxed)
}

/// The large-file watchdog has a shorter deadline than a small request.
pub fn silent_connection() {
    if cfg!(windows) {
        NOBODY.store(true, Ordering::Relaxed);
    }
}

/// Runs `command`, a curl with [`without_answer`]'s option that fetches something small.
pub fn answer(command: &mut Command, deadline: Option<Instant>) -> io::Result<Output> {
    let remaining = deadline.map(|end| end.saturating_duration_since(Instant::now()));
    if let Some(left) = remaining {
        if left.as_millis() == 0 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        command.args(["--max-time", &format!("{:.3}", left.as_secs_f64())]);
    }
    if cfg!(windows) && !NOBODY.load(Ordering::Relaxed) {
        use std::process::Stdio;
        let (since, (say, hear)) = (Instant::now(), std::sync::mpsc::channel());
        let child = command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let child = child.spawn()?;
        // (One that waits in vain ends by itself, a little later.)
        std::thread::spawn(move || say.send(child.wait_with_output()));
        if let Ok(done) = hear.recv_timeout(remaining.map_or(ENOUGH, |left| left.min(ENOUGH))) {
            return done;
        }
        waits_in_vain(since);
        // A second address gets the next request, including the compatibility option.
        if deadline.is_some() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        // (Of two options the later counts, and of these two this one. A place that does not answer
        // at all is given up after 20 seconds, as before.)
        command.args(["--ssl-no-revoke", "--connect-timeout", "14"]);
    }
    command.output()
}

/// The option (without its dashes) with which `curl` goes on where nobody can say whether a server's
/// certificate was taken back. Windows' asks for each, and fails without an answer, as in many
/// networks in China (`CRYPT_E_NO_REVOCATION_CHECK`, #3162). One that was taken back is refused as
/// ever, and all else about certificates stays checked. One from before 7.70 stops at an option it
/// does not know (Windows 10 came with 7.55): it is told not to ask. What is fetched with either is
/// signed, or known by its digest. `None`: no other system's asks.
pub fn without_answer(curl: &Path) -> Option<&'static str> {
    #[cfg(windows)]
    return Some(match version(curl) {
        Some(version) if version >= (7, 70) && !NOBODY.load(Ordering::Relaxed) => {
            "ssl-revoke-best-effort"
        }
        _ => "ssl-no-revoke",
    });
    #[cfg(not(windows))]
    {
        let _ = curl;
        None
    }
}

/// The version in a program's file, its first two numbers.
#[cfg(windows)]
fn version(program: &Path) -> Option<(u32, u32)> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    let name: Vec<u16> = program.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the name ends with a zero, the block is as long as Windows said, and what it points to
    // in it is read only where it is as long as it has to be.
    unsafe {
        let size = GetFileVersionInfoSizeW(name.as_ptr(), std::ptr::null_mut());
        let mut block = vec![0u32; (size as usize).div_ceil(4)];
        if size == 0 || GetFileVersionInfoW(name.as_ptr(), 0, size, block.as_mut_ptr().cast()) == 0
        {
            return None;
        }
        let (mut at, mut length) = (std::ptr::null_mut(), 0);
        let root = [u16::from(b'\\'), 0];
        let there = VerQueryValueW(block.as_ptr().cast(), root.as_ptr(), &mut at, &mut length);
        if there == 0 || (length as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let info = at.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        Some((info.dwFileVersionMS >> 16, info.dwFileVersionMS & 0xffff))
    }
}

/// What it said, to be read: a Chinese Windows' writes its reasons in the code page of its language,
/// not in UTF-8.
pub fn words(said: &[u8]) -> String {
    #[cfg(windows)]
    if std::str::from_utf8(said).is_err()
        && let Ok(text) = crate::code_page::decode(crate::code_page::ansi(), said)
    {
        return text;
    }
    String::from_utf8_lossy(said).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows' own knows the better option (since 2021), and takes it; a program without a version, as
    /// an old one, gets the other, which is as old as Windows' curl. No other system's needs any.
    #[test]
    fn a_curl_gets_the_option_it_knows() {
        let curl = program();
        assert_eq!(
            without_answer(&curl),
            cfg!(windows).then_some("ssl-revoke-best-effort"),
        );
        let other = std::env::current_exe().unwrap();
        let old = cfg!(windows).then_some("ssl-no-revoke");
        assert_eq!(without_answer(&other), old);
        assert_eq!(without_answer(Path::new("nowhere")), old);
        #[cfg(windows)]
        for option in ["--ssl-revoke-best-effort", "--ssl-no-revoke"] {
            let asked = std::process::Command::new(&curl)
                .args(["-q", option, "--version"])
                .output()
                .unwrap();
            assert!(asked.status.success(), "{}", words(&asked.stderr));
        }
    }

    #[test]
    fn what_it_says_is_read_in_the_code_page_of_the_system() {
        assert_eq!(words(b"curl: (35) schannel"), "curl: (35) schannel");
        assert_eq!(words("\u{8bc1}\u{4e66}".as_bytes()), "\u{8bc1}\u{4e66}");
        // (Two characters as a Chinese Windows writes them. Whatever this one's page is, they are letters.)
        let said = words(b"curl: \xd6\xa4\xca\xe9");
        assert!(said.starts_with("curl: ") && said.len() > 6, "{said}");
        assert_eq!(said.contains('\u{fffd}'), !cfg!(windows), "{said}");
    }

    #[test]
    fn the_systems_proxy_is_found() {
        assert_eq!(
            proxy_of_windows("127.0.0.1:7890").unwrap(),
            "127.0.0.1:7890"
        );
        assert_eq!(
            proxy_of_windows("http=a:1;https=b:2;socks=c:3").unwrap(),
            "b:2"
        );
        assert_eq!(
            proxy_of_windows("http=a:1;socks=c:3").unwrap(),
            "socks5h://c:3"
        );
        assert_eq!(proxy_of_windows("http=a:1"), None);
        let mac = "<dictionary> {\n  HTTPEnable : 1\n  HTTPSEnable : 1\n  HTTPSPort : 7890\n  HTTPSProxy : 127.0.0.1\n  SOCKSEnable : 0\n}\n";
        assert_eq!(proxy_of_mac(mac).unwrap(), "127.0.0.1:7890");
        let socks =
            "  HTTPSEnable : 0\n  SOCKSEnable : 1\n  SOCKSPort : 1080\n  SOCKSProxy : ::1\n";
        assert_eq!(proxy_of_mac(socks).unwrap(), "socks5h://[::1]:1080");
        assert_eq!(proxy_of_mac("<dictionary> {\n}\n"), None);
    }
}
