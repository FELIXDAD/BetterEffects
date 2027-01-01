//! Fetching with the system's curl, as the decoder component is: nothing is linked for it. Only
//! https, and nothing of the user or the computer is in what is asked. The proxy of the system
//! counts. For updates, and for whoever else fetches something signed ([`crate::signature`]).

use std::cell::Cell;
use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bae_model::ColdSort as _;

use bae_platform::curl::{self, system_proxy};
use bae_platform::download::{self, Action, Progress, Route};
use bae_platform::process::without_console;

use crate::{Problem, Version};

/// Seconds until there is a connection, and without any data: where another place can be asked
/// ([`first`]), and where not.
const QUICK: [&str; 2] = [download::CONNECT, "8"];
const SMALL: Duration = Duration::from_secs(8);
const PATIENT: [&str; 2] = ["20", "30"];

thread_local! {
    // A rename can take several requests. They share the same deadline.
    static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Places that did not answer, and when: for a while the others are asked before them.
static SILENT: Mutex<Vec<(String, Instant, String)>> = Mutex::new(Vec::new());
const SILENT_FOR: Duration = Duration::from_secs(10 * 60);

const NOWHERE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

fn curl(url: &str, quick: bool) -> Command {
    let program = bae_platform::curl::program();
    let mut command = Command::new(&program);
    // (The tests' pages are on this computer.)
    let only = match url.starts_with("http://127.0.0.1:") {
        true => "=http,https",
        false => "=https",
    };
    let [connects, silent] = if quick { QUICK } else { PATIENT };
    without_console(&mut command)
        .args(["-q", "--silent", "--show-error", "--fail"])
        .args(["--proto", only, "--proto-redir", only])
        .args(["--user-agent", "BAE-update", "--connect-timeout", connects])
        .args(["--speed-limit", "1", "--speed-time", silent])
        .stdin(Stdio::null());
    if let Some(option) = bae_platform::curl::without_answer(&program) {
        command.arg(format!("--{option}"));
    }
    if let Some(proxy) = system_proxy() {
        command.args(["--proxy", &proxy]);
    }
    command
}

/// What curl's exit code and its words mean.
fn failed(code: Option<i32>, said: &[u8]) -> Problem {
    let said = bae_platform::curl::words(said);
    let why = said.trim().strip_prefix("curl: ").unwrap_or(said.trim());
    // (The code is 22, or over HTTP/2 also 56, as where the connection broke. The words are the
    // same: "The requested URL returned error: 404".)
    let status = (why.rsplit_once("returned error: "))
        .and_then(|(_, status)| status.get(..3)?.parse::<u16>().ok());
    match (code, status) {
        // It has no time now, or is broken.
        (_, Some(429 | 500..)) => Problem::NoConnection(why.to_owned()),
        // The page is there, the file is not.
        (_, Some(_)) | (Some(22), None) => Problem::NoPackage,
        // Could not write what came.
        (Some(23), None) => Problem::NoSpace,
        _ => Problem::NoConnection(why.to_owned()),
    }
}

/// What `ask` gets from the first of `places` that has it. For what is signed: the places need
/// not be trusted, one that has something else or nothing is passed over. One that does not
/// answer within seconds is, too, and for a while the others come before it. If
/// a certificate check timed out, Windows can try that place last. Where none has it, the problem is
/// the first one's: where that is silent, that another has nothing says nothing.
pub fn first<T>(
    places: &[String],
    mut ask: impl FnMut(&str) -> Result<T, Problem>,
) -> Result<T, Problem> {
    let mut there = None;
    first_with(places, &mut |place| {
        there = Some(ask(place)?);
        Ok(())
    })?;
    there.ok_or(Problem::NoRelease)
}

/// The same, once for whatever is asked for.
fn first_with(
    places: &[String],
    ask: &mut dyn FnMut(&str) -> Result<(), Problem>,
) -> Result<(), Problem> {
    let silent = |place: &String| {
        let mut silent = SILENT.lock().unwrap();
        silent.retain(|(_, since, _)| since.elapsed() < SILENT_FOR);
        silent.iter().any(|(other, ..)| other == place)
    };
    let mut turns: Vec<&String> = places.iter().collect();
    turns.cold_sort_by_cached_key(|place| (silent(place), !download::preferred(place)));
    let mut why = None;
    let mut answered = false;
    for patient in [false, true] {
        if !patient && places.len() < 2 || answered {
            continue;
        }
        for place in &turns {
            if answered && silent(place) {
                continue;
            }
            let previous = DEADLINE.replace((!patient).then(|| Instant::now() + SMALL));
            let done = ask(place);
            DEADLINE.set(previous);
            match done {
                Ok(()) => {
                    SILENT.lock().unwrap().retain(|(p, ..)| p != *place);
                    return Ok(());
                }
                // (Those are the same whoever is asked.)
                Err(problem @ (Problem::Stopped | Problem::NoSpace | Problem::NoPermission(_))) => {
                    return Err(problem);
                }
                Err(problem) => {
                    tracing::info!("{place}: {problem:?}");
                    match &problem {
                        Problem::NoConnection(why) => {
                            let since = (place.to_string(), Instant::now(), why.clone());
                            SILENT.lock().unwrap().push(since);
                        }
                        _ => answered = true,
                    }
                    why.get_or_insert(problem);
                }
            }
        }
    }
    let first = places.first().filter(|first| silent(first));
    let of_first = first.and_then(|first| {
        let silent = SILENT.lock().unwrap();
        let found = silent.iter().rev().find(|(place, ..)| place == first);
        found.map(|(_, _, why)| Problem::NoConnection(why.clone()))
    });
    Err(of_first.or(why).unwrap_or(Problem::NoRelease))
}

/// The newest release: what `…/releases/latest` says. GitHub sends on to its page (drafts and
/// versions for trying are never that one, and unlike its API it may be asked at any time);
/// another place has a file there with the version in it.
pub(crate) fn latest(releases: &str) -> Result<Version, Problem> {
    let mut url = format!("{releases}/latest");
    // (Where the repository has another name now, its old address leads to the new one first.)
    for _ in 0..4 {
        match says(&url)? {
            Says::Version(version) => return Ok(version),
            Says::Elsewhere(there) => url = there,
        }
    }
    Err(Problem::NoRelease)
}

enum Says {
    Version(Version),
    Elsewhere(String),
}

/// One answer to [`latest`].
fn says(url: &str) -> Result<Says, Problem> {
    let mut command = curl(url, DEADLINE.get().is_some());
    command
        .args(["--write-out", "\n%{redirect_url}", "--max-time", "60"])
        .args(["--max-filesize", "65536"])
        .arg(url);
    let answer = curl::answer(&mut command, DEADLINE.get())
        .map_err(|e| Problem::NoConnection(e.to_string()))?;
    if !answer.status.success() {
        return Err(match failed(answer.status.code(), &answer.stderr) {
            Problem::NoPackage => Problem::NoRelease,
            problem => problem,
        });
    }
    let said = String::from_utf8_lossy(&answer.stdout);
    let (file, page) = said.rsplit_once('\n').unwrap_or_default();
    let version = match page.trim() {
        "" => Version::parse(file.trim().trim_start_matches('v')),
        page if page.ends_with("/releases/latest") => return Ok(Says::Elsewhere(page.to_owned())),
        page => page
            .rsplit_once("/releases/tag/")
            .and_then(|(_, tag)| Version::of_tag(tag)),
    };
    version.map(Says::Version).ok_or(Problem::NoRelease)
}

/// Where `url` leads in the end. That is how GitHub says which release is the newest, and what a
/// repository is called now. [`Problem::NoPackage`]: there is nothing.
pub fn leads_to(url: &str) -> Result<String, Problem> {
    let mut command = curl(url, DEADLINE.get().is_some());
    command
        .args(["--head", "--location", "--max-redirs", "10"])
        .args(["--output", NOWHERE, "--max-time", "60"])
        .args(["--write-out", "%{url_effective}"])
        .arg(url);
    let answer = curl::answer(&mut command, DEADLINE.get())
        .map_err(|e| Problem::NoConnection(e.to_string()))?;
    match answer.status.success() {
        true => Ok(String::from_utf8_lossy(&answer.stdout).trim().to_owned()),
        false => Err(failed(answer.status.code(), &answer.stderr)),
    }
}

/// Whether `url` itself says that there is nothing (404). Somewhere else it may lead to is not asked,
/// as from there may come no answer for long: GitHub sends on to another of its hosts for a file
/// that is there. Whatever else is said is no, and so is no answer within seconds.
pub fn is_missing(url: &str) -> bool {
    let answer = curl(url, DEADLINE.get().is_some())
        .args(["--head", "--output", NOWHERE])
        .args(["--connect-timeout", QUICK[0], "--max-time", QUICK[1]])
        .args(["--write-out", "%{http_code}"])
        .arg(url)
        .output();
    answer.is_ok_and(|answer| answer.stdout == b"404")
}

/// The file at `url` as text, of at most `limit` bytes. A lone address has a minute.
pub fn text(url: &str, limit: u64) -> Result<String, Problem> {
    Ok(request_text(url, limit, None)?.0)
}

/// Ask for a signed document only if it changed. The caller must already
/// hold the verified body for the same address before sending its tag.
pub fn conditional_text(
    url: &str,
    limit: u64,
    tag: &str,
) -> Result<Option<(String, String)>, Problem> {
    let (text, meta) = request_text(url, limit, Some(tag))?;
    let (status, next) = meta.split_once('\t').ok_or(Problem::NotSigned)?;
    match status {
        "304" if valid_tag(tag) => Ok(None),
        "200" => Ok(Some((
            text,
            if valid_tag(next) {
                next.into()
            } else {
                String::new()
            },
        ))),
        _ => Err(Problem::NotSigned),
    }
}

fn valid_tag(s: &str) -> bool {
    let s = s.strip_prefix("W/").unwrap_or(s);
    (2..=512).contains(&s.len())
        && s.starts_with('"')
        && s.ends_with('"')
        && s.as_bytes()[1..s.len() - 1]
            .iter()
            .all(|b| b.is_ascii_graphic() && *b != b'"')
}

fn request_text(url: &str, limit: u64, tag: Option<&str>) -> Result<(String, String), Problem> {
    let mut command = curl(url, DEADLINE.get().is_some());
    if let Some(tag) = tag {
        if valid_tag(tag) {
            command.args(["--header", &format!("If-None-Match: {tag}")]);
        }
        command.args(["--write-out", "\n%{http_code}\t%header{etag}"]);
    }
    command
        .args(["--location", "--max-time", "60"])
        .args(["--max-filesize", &limit.to_string()])
        .arg(url);
    let answer = curl::answer(&mut command, DEADLINE.get())
        .map_err(|e| Problem::NoConnection(e.to_string()))?;
    if !answer.status.success() {
        return Err(failed(answer.status.code(), &answer.stderr));
    }
    let mut text = String::from_utf8(answer.stdout).map_err(|_| Problem::NotSigned)?;
    let mut meta = String::new();
    if tag.is_some() {
        let start = text.rfind('\n').ok_or(Problem::NotSigned)?;
        meta = text.split_off(start + 1);
        text.pop();
    }
    if text.len() as u64 > limit {
        return Err(Problem::NotSigned);
    }
    Ok((text, meta))
}

/// A download that ends with whoever started it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Either a cancel button or an updater which can also pause during playback.
pub enum Control<'a> {
    Stop(&'a AtomicBool),
    Update(&'a crate::Go),
}

impl Control<'_> {
    fn running(&self) -> bool {
        match self {
            Self::Stop(stop) => !stop.load(Ordering::Relaxed),
            Self::Update(go) => !go.paused(),
        }
    }
}

/// Download byte-identical copies. Return the index that finished it, only after the
/// caller has checked the whole file against a trusted size and digest.
pub fn verified(
    urls: &[String],
    to: &Path,
    size: u64,
    control: Control<'_>,
    at: &dyn Fn(Progress),
    check: &dyn Fn() -> Result<bool, Problem>,
) -> Result<usize, Problem> {
    if urls.is_empty() {
        return Err(Problem::NoRelease);
    }
    let mut route = Route::new(urls);
    if route.multiple
        && SILENT.lock().unwrap().iter().any(|(place, when, _)| {
            when.elapsed() < SILENT_FOR && urls[route.current()].starts_with(place)
        })
    {
        route.switch();
    }
    let mut why = None;
    let remove = || std::fs::remove_file(to).map_err(|e| Problem::of(&e, to));
    if download::size(to) > size {
        remove()?;
    }
    loop {
        if let Control::Update(go) = &control {
            go.wait().map_err(|_| Problem::Stopped)?;
        } else if !control.running() {
            return Err(Problem::Stopped);
        }
        let index = route.current();
        let url = &urls[index];
        let before = download::size(to);
        let result = if before == size {
            Ok(true)
        } else {
            if route.multiple && route.patient {
                curl::silent_connection();
            }
            let mut command = curl(url, !route.patient);
            command.args(["--continue-at", "-"]);
            bring(command, url, to, size, &control, at, &mut route)
        };
        let problem = match result {
            Ok(false) => {
                route.switch();
                continue;
            }
            Ok(true) if check()? => {
                route.verified(url);
                return Ok(index);
            }
            Ok(true) => {
                remove()?;
                // A prefix from disk or another host may have caused the mismatch.
                // Give this host one clean attempt before blaming it.
                if before != 0 && route.multiple {
                    continue;
                }
                Problem::Damaged
            }
            Err((Some(33), _)) if before > 0 => {
                // The server explicitly refused to resume.
                remove()?;
                continue;
            }
            Err((_, Problem::Stopped)) if matches!(&control, Control::Update(_)) => continue,
            Err((_, p @ (Problem::Stopped | Problem::NoSpace | Problem::NoPermission(_)))) => {
                return Err(p);
            }
            Err((_, p)) => p,
        };
        let resume = matches!(problem, Problem::NoConnection(_)).then(|| download::size(to));
        why.get_or_insert(problem);
        if !route.failed(resume) {
            return Err(why.unwrap());
        }
    }
}

/// `url` as the file `to`, where nobody says how large it is: a zip that is made while it is
/// sent. More than `most` bytes are [`Problem::Damaged`]. Begins anew each time.
pub fn unmeasured(
    url: &str,
    to: &Path,
    most: u64,
    stop: &AtomicBool,
    at: &dyn Fn(Progress),
) -> Result<(), Problem> {
    let _ = std::fs::remove_file(to);
    let mut route = Route::new(&[]);
    bring(
        curl(url, false),
        url,
        to,
        most,
        &Control::Stop(stop),
        at,
        &mut route,
    )
    .map(|_| ())
    .map_err(|(_, problem)| problem)
}

/// Runs `command` for `url`. With what went wrong comes curl's exit code.
fn bring(
    mut command: Command,
    url: &str,
    to: &Path,
    most: u64,
    control: &Control<'_>,
    at: &dyn Fn(Progress),
    route: &mut Route,
) -> Result<bool, (Option<i32>, Problem)> {
    let there = || download::size(to);
    let before = there();
    route.start(Instant::now(), before);
    command
        .args(["--location", "--retry-delay", "2"])
        // (Another place goes on just as well.)
        .args(["--retry", if route.patient { "3" } else { "0" }])
        .args(["--max-filesize", &most.to_string(), "--output"])
        .arg(to)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let other = |e: io::Error| (None, Problem::Other(e.to_string()));
    let mut running = Running(command.spawn().map_err(other)?);
    let status = loop {
        if !control.running() {
            return Err((None, Problem::Stopped));
        }
        if let Some(status) = running.0.try_wait().map_err(other)? {
            break status;
        }
        let come = there();
        // (An older curl does not count what nobody told it the size of.)
        if come > most {
            drop(running);
            let _ = std::fs::remove_file(to);
            return Err((None, Problem::Damaged));
        }
        match route.sample(Instant::now(), come) {
            Action::Continue => at(route.meter.progress),
            Action::Switch => return Ok(false),
            Action::Stalled => {
                if come == before {
                    curl::silent_connection();
                }
                return Err((None, Problem::NoConnection("Timed out".into())));
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if status.success() && there() <= most {
        return Ok(true);
    }
    let mut said = Vec::new();
    if let Some(mut errors) = running.0.stderr.take() {
        let _ = io::Read::read_to_end(&mut errors, &mut said);
    }
    // More than there should be is not what was signed.
    if status.success() || status.code() == Some(63) {
        let _ = std::fs::remove_file(to);
        return Err((None, Problem::Damaged));
    }
    Err((status.code(), failed(status.code(), &said)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For a page on the net, on a computer whose way there is not as it should be: what the updater is
    /// told (`BAE_ASK=https://github.com/…/releases`).
    #[test]
    #[ignore = "asks the net"]
    fn a_page_on_the_net() {
        let releases = std::env::var("BAE_ASK").unwrap();
        println!("SAID {:?}", latest(&releases));
    }

    #[test]
    fn a_file_that_is_not_there_is_an_answer() {
        let of = |code, said: &str| failed(Some(code), said.as_bytes());
        for code in [22, 56] {
            let said =
                |status| format!("curl: ({code}) The requested URL returned error: {status}\n");
            for status in ["404", "410", "403", "404 Not Found"] {
                assert_eq!(
                    of(code, &said(status)),
                    Problem::NoPackage,
                    "{code} {status}"
                );
            }
            for status in ["429", "500", "503"] {
                assert!(matches!(of(code, &said(status)), Problem::NoConnection(_)));
            }
        }
        assert_eq!(of(22, ""), Problem::NoPackage);
        let broke = "curl: (56) Recv failure: Connection reset by peer";
        assert!(matches!(of(56, broke), Problem::NoConnection(_)));
        assert_eq!(
            of(23, "curl: (23) Failure writing output"),
            Problem::NoSpace
        );
    }

    /// GitHub cannot be reached and the other place has nothing (yet): what is said is that,
    /// the first time and while it is known, and not that there is no new version.
    #[test]
    fn a_silent_first_place_is_the_problem() {
        let places = ["https://first.example", "https://second.example"].map(str::to_owned);
        for again in 0..2 {
            let mut asked = Vec::new();
            let said = first::<()>(&places, |place| {
                asked.push(place.to_owned());
                Err(match place == places[0] {
                    true => Problem::NoConnection("no route".into()),
                    false => Problem::NoRelease,
                })
            });
            assert_eq!(
                said,
                Err(Problem::NoConnection("no route".into())),
                "{again}"
            );
            assert!(asked.contains(&places[1]));
        }
        // It answers again: what it says counts.
        SILENT
            .lock()
            .unwrap()
            .retain(|(place, ..)| *place != places[0]);
        let said = first::<()>(&places, |_| Err(Problem::NoPackage));
        assert_eq!(said, Err(Problem::NoPackage));
    }
}
