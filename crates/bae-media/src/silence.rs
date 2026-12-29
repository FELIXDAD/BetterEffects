//! A system video decoder that does not answer. With its driver stuck, macOS's waits a
//! minute, then says that the data are bad; every further try leaves a process that cannot
//! end, and only restarting the computer helps. So the calls into it are made on a thread of
//! their own ([`Helper`]). It is left behind once the decoder has had data for [`LIMIT`] and
//! given nothing back; the processor decodes from then on.
//!
//! Only the decoder's time counts, not the disk's: a [`Watch`] runs from where data are handed
//! over. A busy computer may take that long, too. So an answer that comes after all, from
//! where it was given up, puts everything back as it was.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bae_gpu::warm_up::Favour;
use parking_lot::Mutex;

/// How long a decoder may hold data and give nothing back. (`Instant` stands still while the
/// computer sleeps.)
pub(crate) const LIMIT: Duration = Duration::from_secs(5);

/// Between two looks at a call that has not come back.
const LOOK: Duration = Duration::from_millis(100);

/// The computer's decoder, as every source of the program knows it.
pub(crate) static SYSTEM: System = System::new(LIMIT);

/// What is known of a system decoder. (Tests have ones of their own.)
#[derive(Debug)]
pub(crate) struct System {
    pub limit: Duration,
    silent: AtomicBool,
    answered: Mutex<Option<Instant>>,
    /// Tests: where its calls wait.
    #[cfg(test)]
    pub stuck: Mutex<Option<std::sync::Arc<tests::Stuck>>>,
}

impl System {
    pub const fn new(limit: Duration) -> Self {
        Self {
            limit,
            silent: AtomicBool::new(false),
            answered: Mutex::new(None),
            #[cfg(test)]
            stuck: Mutex::new(None),
        }
    }

    /// Whether it does not answer: nothing should be asked of it.
    pub fn is_silent(&self) -> bool {
        self.silent.load(Ordering::Acquire)
    }

    fn answer(&self) {
        *self.answered.lock() = Some(Instant::now());
        if self.is_silent() && self.silent.swap(false, Ordering::AcqRel) {
            tracing::info!("the system's video decoder answers again");
        }
    }

    /// Something was given up after `quiet`. It is the decoder as a whole, unless others had
    /// answers meanwhile: then it is that one movie.
    fn give_up(&self, quiet: Duration) {
        let elsewhere = self.answered.lock().is_some_and(|at| at.elapsed() < quiet);
        if elsewhere {
            tracing::warn!("the system's video decoder does not answer for one movie");
        } else if !self.silent.swap(true, Ordering::AcqRel) {
            tracing::warn!(
                "the system's video decoder has not answered for {:.1} s: the processor decodes from now on",
                quiet.as_secs_f64()
            );
        }
    }
}

/// What one decoder was given and has not given back.
#[derive(Debug)]
pub(crate) struct Watch {
    system: &'static System,
    /// Whether its answers are the hardware's.
    hardware: bool,
    held: Mutex<Held>,
}

#[derive(Debug, Default)]
struct Held {
    pieces: usize,
    /// Since when it holds something without a sign of life.
    since: Option<Instant>,
    /// It gave a picture, since it was given up if it was.
    answered: bool,
}

impl Watch {
    pub fn new(system: &'static System, hardware: bool) -> Self {
        Self {
            system,
            hardware,
            held: Mutex::default(),
        }
    }

    /// The decoder gets something now, or is called.
    pub fn hand_over(&self) {
        let mut held = self.held.lock();
        held.pieces += 1;
        held.since.get_or_insert_with(Instant::now);
    }

    /// One piece came back, or a call; `answer`: with what was asked for, not an error.
    pub fn given_back(&self, answer: bool) {
        let mut held = self.held.lock();
        held.pieces = held.pieces.saturating_sub(1);
        held.since = (held.pieces > 0).then(Instant::now);
        held.answered |= answer;
        drop(held);
        if answer && self.hardware {
            self.system.answer();
        }
    }

    /// How long it has held something and given no sign of life.
    pub fn quiet(&self) -> Duration {
        let since = self.held.lock().since;
        since.map_or(Duration::ZERO, |at| at.elapsed())
    }

    /// Nobody waits for it any more.
    pub fn give_up(&self) {
        self.held.lock().answered = false;
        if self.hardware {
            self.system.give_up(self.quiet());
        }
    }

    /// Whether it gave a picture; once given up: after that.
    pub fn answered(&self) -> bool {
        self.held.lock().answered
    }

    /// Whether the call into the decoder may be made: always, but where a test has it wait,
    /// and fail in the end.
    pub fn passes(&self) -> bool {
        #[cfg(test)]
        {
            // (Not locked while it waits.)
            let stuck = self.system.stuck.lock().clone();
            if let Some(stuck) = stuck.filter(|_| self.hardware) {
                return stuck.wait();
            }
        }
        true
    }
}

type Job = Box<dyn FnOnce() + Send>;

/// A thread for calls that may not come back. It is favoured as whoever waits for it.
#[derive(Debug)]
pub(crate) struct Helper(mpsc::Sender<(Favour, Job)>);

impl Helper {
    pub fn start() -> std::io::Result<Self> {
        let (jobs, todo) = mpsc::channel::<(Favour, Job)>();
        std::thread::Builder::new()
            .name("bae-decoder".into())
            .spawn(move || {
                let mut has = None;
                while let Ok((favour, job)) = todo.recv() {
                    if has.replace(favour) != Some(favour) {
                        favour.take();
                    }
                    job();
                }
            })?;
        Ok(Self(jobs))
    }

    /// What `work` returns. `None` when `patient` says no before it has: `work` goes on without
    /// anybody waiting, what it returns is dropped there, and this helper is to be dropped.
    pub fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        mut patient: impl FnMut() -> bool,
    ) -> Option<T> {
        let (done, waiting) = mpsc::sync_channel(1);
        let job = move || {
            let _ = done.send(work());
        };
        self.0.send((Favour::here(), Box::new(job))).ok()?;
        loop {
            match waiting.recv_timeout(LOOK) {
                Ok(result) => return Some(result),
                Err(mpsc::RecvTimeoutError::Timeout) if patient() => {}
                Err(mpsc::RecvTimeoutError::Timeout) => return None,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    panic!("the decoder's thread ended with a panic")
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use parking_lot::Condvar;

    use super::*;

    /// Where a decoder that does not answer waits, until a test lets it go on or fail.
    #[derive(Debug, Default)]
    pub(crate) struct Stuck {
        ends: Mutex<Option<bool>>,
        changed: Condvar,
    }

    impl Stuck {
        pub fn wait(&self) -> bool {
            let mut ends = self.ends.lock();
            loop {
                match *ends {
                    Some(goes_on) => return goes_on,
                    None => self.changed.wait(&mut ends),
                }
            }
        }

        pub fn end(&self, goes_on: bool) {
            *self.ends.lock() = Some(goes_on);
            self.changed.notify_all();
        }
    }

    /// A system of a test's own.
    pub(crate) fn system(limit: Duration) -> &'static System {
        Box::leak(Box::new(System::new(limit)))
    }

    /// Waits until `is` holds, ten seconds at most.
    pub(crate) fn soon(is: impl Fn() -> bool) -> bool {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(10) {
            if is() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    const SHORT: Duration = Duration::from_millis(300);

    /// Hands one piece over on a helper and waits for it as a source does.
    fn decode(watch: &Arc<Watch>) -> Option<bool> {
        let watched = watch.clone();
        let work = move || {
            watched.hand_over();
            let passes = watched.passes();
            watched.given_back(passes);
            passes
        };
        let helper = Helper::start().unwrap();
        let done = helper.run(work, || watch.quiet() < SHORT);
        if done.is_none() {
            watch.give_up();
        }
        done
    }

    /// Given up after the limit, not after the minute it takes; and an answer that comes
    /// after all is told of everywhere.
    #[test]
    fn a_decoder_that_answers_late_is_believed_again() {
        let system = system(SHORT);
        let stuck = Arc::<Stuck>::default();
        *system.stuck.lock() = Some(stuck.clone());
        let watch = Arc::new(Watch::new(system, true));
        let began = Instant::now();
        assert_eq!(decode(&watch), None);
        assert!(began.elapsed() >= SHORT, "it had its time");
        assert!(system.is_silent());
        assert!(!watch.answered());
        stuck.end(true);
        assert!(soon(|| watch.answered() && !system.is_silent()));
    }

    /// The minute is over and it says "bad data": no answer.
    #[test]
    fn an_error_in_the_end_is_no_answer() {
        let system = system(SHORT);
        let stuck = Arc::<Stuck>::default();
        *system.stuck.lock() = Some(stuck.clone());
        let watch = Arc::new(Watch::new(system, true));
        assert_eq!(decode(&watch), None);
        stuck.end(false);
        assert!(soon(|| watch.quiet() == Duration::ZERO), "it came back");
        assert!(system.is_silent() && !watch.answered());
    }

    /// Others had pictures meanwhile: it is this movie, not the decoder.
    #[test]
    fn one_movie_that_gets_no_answer_does_not_speak_for_the_others() {
        let system = system(SHORT);
        let other = Watch::new(system, true);
        let watch = Watch::new(system, true);
        watch.hand_over();
        std::thread::sleep(Duration::from_millis(20));
        other.hand_over();
        other.given_back(true);
        watch.give_up();
        assert!(!system.is_silent());
    }

    /// What the disk takes does not count, nor a decoder that is slow and gives signs of life.
    #[test]
    fn only_the_decoders_own_silence_counts() {
        let watch = Watch::new(system(SHORT), true);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(watch.quiet(), Duration::ZERO, "it has nothing");
        watch.hand_over();
        watch.hand_over();
        std::thread::sleep(Duration::from_millis(60));
        assert!(watch.quiet() >= Duration::from_millis(60));
        watch.given_back(true);
        assert!(watch.quiet() < Duration::from_millis(60), "one came back");
        watch.given_back(true);
        assert_eq!(watch.quiet(), Duration::ZERO, "all came back");
    }

    /// The processor's pictures say nothing of the hardware.
    #[test]
    fn the_processors_pictures_do_not_end_the_silence() {
        let system = system(SHORT);
        let hardware = Watch::new(system, true);
        hardware.hand_over();
        hardware.give_up();
        assert!(system.is_silent());
        let processor = Watch::new(system, false);
        processor.hand_over();
        processor.given_back(true);
        assert!(processor.answered() && system.is_silent());
    }

    /// Work that takes long is waited for as long as `patient` says; the helper takes the next.
    #[test]
    fn a_helper_waits_and_goes_on() {
        let helper = Helper::start().unwrap();
        let slow = || {
            std::thread::sleep(LOOK * 3);
            1
        };
        assert_eq!(helper.run(slow, || true), Some(1));
        assert_eq!(helper.run(|| 2, || false), Some(2));
    }

    /// Its thread is favoured as the one that waits, each time.
    #[test]
    fn a_helper_is_favoured_as_whoever_waits() {
        std::thread::spawn(|| {
            let helper = Helper::start().unwrap();
            for raised in [true, false, true] {
                bae_gpu::warm_up::raise_priority(raised);
                let there = helper.run(Favour::here, || true);
                assert_eq!(there, Some(Favour::here()));
            }
        })
        .join()
        .unwrap();
    }
}
