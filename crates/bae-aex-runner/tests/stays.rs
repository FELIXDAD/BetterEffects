//! General plug-ins that stay ([`bae_aex_host::stay`]), with one of BAE's own
//! (`examples/stays.rs`), started, called and ended as those of others.

mod install;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use bae_aex_host::ipc::{PluginScript, Runner, RunnerError, ScriptOutcome};
use bae_aex_host::stay::{Keys, MenuCommand, Now, Resident, Serves};
use install::{RUNNER, install};

/// BAE comes to run this script so much later.
const SLOW: &str = "'slow'";
const TAKES: Duration = Duration::from_secs(3);

/// BAE for the plug-in.
struct Bae {
    ended: Sender<String>,
    commands: Sender<Vec<MenuCommand>>,
}

impl Serves for Bae {
    fn script(&mut self, asked: &PluginScript) -> ScriptOutcome {
        if asked.source == SLOW {
            std::thread::sleep(TAKES);
        }
        (Ok(format!("ran {}", asked.source)), 7)
    }

    fn commands(&mut self, all: Vec<MenuCommand>) {
        let _ = self.commands.send(all);
    }

    fn in_front(&mut self, _process: u32, _window: usize) {
        #[cfg(windows)]
        // SAFETY: a process and a window of it.
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging as ui;
            ui::AllowSetForegroundWindow(_process);
            ui::SetForegroundWindow(_window as _);
        }
    }

    fn ended(self, why: RunnerError) {
        let _ = self.ended.send(why.to_string());
    }
}

/// The plug-in, started, and what it writes down.
struct Trial {
    resident: Resident,
    ended: Receiver<String>,
    commands: Receiver<Vec<MenuCommand>>,
    /// The one it has.
    command: MenuCommand,
    log: PathBuf,
    _folder: tempfile::TempDir,
}

impl Trial {
    fn start(owner: usize) -> Trial {
        // (The runner has the variable from here; one at a time.)
        let folder = tempfile::tempdir().unwrap();
        let plugin = install(folder.path(), "stays", true);
        let log = folder.path().join("log.txt");
        // SAFETY: the tests that read or write it wait for each other ([`alone`]).
        unsafe { std::env::set_var("BAE_TEST_STAYS", &log) };
        let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
        let stays = runner.stay(&plugin, owner).unwrap();
        assert!(stays.idle);
        let [command] = &stays.commands[..] else {
            panic!("{stays:?}");
        };
        let (window, by_name) = (7, -2);
        assert_eq!((command.menu, command.after), (window, by_name));
        assert_eq!(command.name, "BAE Stays");
        let (tell, ended) = channel();
        let (tell_commands, commands) = channel();
        let bae = Bae {
            ended: tell,
            commands: tell_commands,
        };
        let resident = Resident::new(runner, bae).unwrap();
        Trial {
            resident,
            ended,
            commands,
            command: command.clone(),
            log,
            _folder: folder,
        }
    }

    fn front(&self, front: bool) {
        self.is(front, Vec::new(), false);
    }

    /// BAE keeps the combinations of keys `kept` for itself.
    #[cfg(windows)]
    fn front_with(&self, front: bool, kept: Vec<Keys>) {
        self.is(front, kept, false);
    }

    fn is(&self, front: bool, kept: Vec<Keys>, rests: bool) {
        self.resident.tell(Now {
            front,
            hidden_palettes: false,
            active_comp: None,
            stamp: 1,
            selected: 0,
            chinese: false,
            kept,
            rests,
        });
    }

    fn lines(&self) -> Vec<String> {
        let log = std::fs::read_to_string(&self.log).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }

    fn calls(&self) -> usize {
        self.lines().iter().filter(|line| *line == "idle").count()
    }

    fn does(&self, what: &str) {
        // (Whole at once: the plug-in looks for it all the time.)
        let new = self.log.with_extension("new");
        std::fs::write(&new, what).unwrap();
        std::fs::rename(new, self.log.with_extension("do")).unwrap();
    }

    fn waits_for(&self, line: &str) {
        until(line, || self.lines().iter().any(|l| l == line));
    }
}

fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "waited for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// One of these tests at a time.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn tracker_options_survive_two_independent_runners() {
    let _one = alone();
    let folder = tempfile::tempdir().unwrap();
    let plugin = install(folder.path(), "tracker_answers", true);
    std::fs::write(
        folder.path().join("examiner-folder.txt"),
        folder.path().to_str().unwrap(),
    )
    .unwrap();
    let mut data = None;
    for value in [1, 2] {
        let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
        runner
            .restore_tracker(&plugin, "BAE Test Tracker".into(), data)
            .unwrap();
        let flat = runner.tracker_options().unwrap();
        assert_eq!(&*flat, &[value]);
        runner.close_tracker().unwrap();
        data = Some(flat);
    }
}

#[test]
fn a_registered_point_tracker_does_not_need_an_idle_loop() {
    let _one = alone();
    let folder = tempfile::tempdir().unwrap();
    let plugin = install(folder.path(), "tracker_answers", true);
    std::fs::write(
        folder.path().join("examiner-folder.txt"),
        folder.path().to_str().unwrap(),
    )
    .unwrap();
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    let stays = runner.stay(&plugin, 0).unwrap();
    assert!(!stays.resident());
    let trackers = stays.trackers.unwrap();
    assert_eq!(trackers.len(), 1);
    let tracker = &trackers[0];
    assert_eq!(tracker.name, "BAE Test Tracker");
    let text = std::fs::read_to_string(folder.path().join("answers.tsv")).unwrap();
    assert!(text.contains("AEGP_RegisterTracker\tv1\tstart\t0"));
    assert!(!text.contains("setup\tallocate"));
    let mut analysis = Runner::start(Path::new(RUNNER)).unwrap();
    analysis
        .open_tracker(&plugin, tracker.match_name.clone())
        .unwrap();
    analysis.close_tracker().unwrap();
    let text = std::fs::read_to_string(folder.path().join("answers.tsv")).unwrap();
    assert!(
        text.contains("AEGP_GetInstanceData\tread\ttracker\t0\ttrue"),
        "{text}"
    );
    assert!(
        text.contains("AEGP_GetGlobalData\tread\ttracker\t0\ttrue"),
        "{text}"
    );
    assert!(!text.contains("prepare\tallocate"));
}

#[test]
fn tracker_preserves_fractional_bounds_and_ignores_disabled_points() {
    use bae_aex_host::ipc::{TrackFrame, TrackPoint};
    let _one = alone();
    let folder = tempfile::tempdir().unwrap();
    let plugin = install(folder.path(), "tracker_answers", true);
    std::fs::write(
        folder.path().join("examiner-folder.txt"),
        folder.path().to_str().unwrap(),
    )
    .unwrap();
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    runner
        .open_tracker(&plugin, "BAE Test Tracker".into())
        .unwrap();
    let point = TrackPoint {
        feature: [-1.25, 1.25, 2.75, 4.25],
        search: [-3., -2., 8., 12.],
        reference: 0,
        enabled: true,
    };
    let frame = TrackFrame {
        pictures: vec![[6, 4]],
        current: 0,
        points: vec![
            point,
            TrackPoint {
                enabled: false,
                ..point
            },
        ],
    };
    let located = runner
        .track(frame, |memory, ranges, _| {
            memory[ranges[0].clone()].fill(0);
            let first = ranges[0].start + 6 * 4;
            memory[first..first + 4].copy_from_slice(&[255, 11, 22, 33]);
            Ok(())
        })
        .unwrap();
    assert_eq!(located, [[1.75, 2.75, 0.875], [0.75, 2.75, 0.]]);
    runner.close_tracker().unwrap();
    let text = std::fs::read_to_string(folder.path().join("answers.tsv")).unwrap();
    assert!(
        text.contains("feature\tworld\ttrack\t0\t3 3 Some([255, 11, 22, 33])"),
        "{text}"
    );
    assert!(text.contains("enabled\t1\ttrack\t0\t0"), "{text}");
    assert!(text.contains("cancelled\tvalue\ttracker\t0\t0"), "{text}");
}

#[test]
fn point_tracking_uses_the_selected_world_and_keeps_context_between_frames() {
    use bae_aex_host::ipc::{TrackFrame, TrackPoint};
    let _one = alone();
    let folder = tempfile::tempdir().unwrap();
    let plugin = install(folder.path(), "tracker_answers", true);
    std::fs::write(
        folder.path().join("examiner-folder.txt"),
        folder.path().to_str().unwrap(),
    )
    .unwrap();
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    runner
        .open_tracker(&plugin, "BAE Test Tracker".into())
        .unwrap();
    let point = TrackPoint {
        feature: [2., 4., 6., 8.],
        search: [0., 0., 12., 16.],
        reference: 0,
        enabled: true,
    };
    for pass in 0..2 {
        let frame = TrackFrame {
            pictures: vec![[16, 16], [32, 24]],
            current: 1,
            points: vec![
                point,
                TrackPoint {
                    enabled: false,
                    ..point
                },
            ],
        };
        let result = runner
            .track(frame, |memory, ranges, reused| {
                assert_eq!(reused, pass != 0);
                if !reused {
                    memory[ranges[0].clone()].fill(42);
                    let first = ranges[0].start + (4 * 16 + 2) * 4;
                    memory[first..first + 4].copy_from_slice(&[255, 77, 128, 179]);
                }
                memory[ranges[1].clone()].fill(1 + pass);
                Ok(())
            })
            .unwrap();
        assert_eq!(result, [[5., 6., 0.875], [4., 6., 0.]]);
    }
    runner.close_tracker().unwrap();
    let text = std::fs::read_to_string(folder.path().join("answers.tsv")).unwrap();
    for row in [
        "source\tsize\ttrack\t0\t2 32 24",
        "frame\tworld\ttrack\t0\t32 24 Some([2, 2, 2, 2])",
        "feature\tworld\ttrack\t0\t4 4 Some([255, 77, 128, 179])",
        "AEGP_GetTrackData\tread\ttracker\t0\ttrue",
    ] {
        assert!(text.contains(row), "{text}");
    }
}

#[test]
fn monitor_delivers_the_coalesced_output_time_and_reports_errors_before_end() {
    let _one = alone();
    let folder = tempfile::tempdir().unwrap();
    let plugin = install(folder.path(), "monitor_answers", true);
    std::fs::write(
        folder.path().join("examiner-folder.txt"),
        folder.path().to_str().unwrap(),
    )
    .unwrap();
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    let stays = runner.stay(&plugin, 0).unwrap();
    assert_eq!(stays.monitors, Some(true));
    let log = folder.path().join("answers.tsv");
    let (ended, _ended) = channel();
    let (commands, _commands) = channel();
    let resident = Resident::new(runner, Bae { ended, commands }).unwrap();
    let target = resident.listener();
    use bae_aex_host::stay::{End, QueueEvent, QueueTask};
    for event in [
        QueueEvent::Begin {
            session: 5,
            project: String::new(),
            items: vec![QueueTask {
                id: 6,
                ..Default::default()
            }],
        },
        QueueEvent::Started(6),
        QueueEvent::Frame {
            item: 6,
            done: 4,
            total: 9,
            at: Some((19, bae_model::Time::ONE_SECOND)),
            thumbnail: Some((2, 2, (0..16).collect())),
        },
        QueueEvent::Finished {
            item: 6,
            status: End::Failed("disk full".into()),
        },
        QueueEvent::End,
    ] {
        target.send(std::sync::Arc::new(event));
    }
    until("queue ended", || {
        std::fs::read_to_string(&log).is_ok_and(|s| s.contains("listener\tfinish\tcallback"))
    });
    let text = std::fs::read_to_string(&log).unwrap();
    let lines: Vec<_> = text
        .lines()
        .filter(|s| s.starts_with("entered\t"))
        .map(|s| s.split('\t').nth(1).unwrap())
        .collect();
    assert_eq!(
        lines,
        ["start", "item", "frame", "log", "done", "finish"],
        "{text}"
    );
    assert!(
        text.contains("listener\tlog\tcallback\t0\t5 6 1 1"),
        "{text}"
    );
    for (key, value) in [("Frame Number", "19"), ("Time", "1")] {
        assert!(
            text.lines()
                .any(|line| line.starts_with("AEGP_GetJobItemFrameProperty\t")
                    && line.contains(&format!("\"{key}\""))
                    && line.contains(&format!("\"{value}\""))),
            "{text}"
        );
    }
    assert!(
        text.contains("row=[04, 05, 06, 07, 08, 09, 0a, 0b] end=[08, 09, 0a, 0b, 0c, 0d, 0e, 0f]"),
        "{text}"
    );
}

#[test]
fn a_queue_listener_stays_without_an_idle_hook() {
    let _one = alone();
    let folder = tempfile::tempdir().unwrap();
    let plugin = install(folder.path(), "monitor_answers", true);
    std::fs::write(
        folder.path().join("examiner-folder.txt"),
        folder.path().to_str().unwrap(),
    )
    .unwrap();
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    let stays = runner.stay(&plugin, 0).unwrap();
    assert!(!stays.idle && stays.commands.is_empty());
    assert_eq!(stays.monitors, Some(true));
    assert!(stays.resident());
    let log = folder.path().join("answers.tsv");
    let text = std::fs::read_to_string(&log).unwrap();
    assert_eq!(text.matches("AEGP_RegisterListener\t").count(), 2);
    assert!(text.contains("AEGP_DeregisterListener\tqueue\tstart\t0"));
    use bae_aex_host::stay::{End, QueueEvent, QueueModule, QueueTask};
    let (tell, _ended) = channel();
    let (tx, _commands) = channel();
    let resident = Resident::new(
        runner,
        Bae {
            ended: tell,
            commands: tx,
        },
    )
    .unwrap();
    let target = resident.listener();
    for event in [
        QueueEvent::Begin {
            session: 41,
            project: "試験.bae".into(),
            items: vec![QueueTask {
                id: 93,
                settings: vec![("Quality".into(), "Best".into())],
                outputs: vec![
                    QueueModule {
                        settings: vec![("Channels".into(), "RGBA".into())],
                        properties: vec![("File Name".into(), "Movie".into())],
                        warnings: vec!["Missing".into()],
                    },
                    QueueModule::default(),
                ],
            }],
        },
        QueueEvent::Started(93),
        QueueEvent::Warning {
            item: 93,
            module: 0,
            text: "Missing".into(),
        },
        QueueEvent::Warning {
            item: 93,
            module: 1,
            text: "Missing".into(),
        },
        QueueEvent::Warning {
            item: 93,
            module: 1,
            text: "Missing".into(),
        },
        QueueEvent::Frame {
            item: 93,
            done: 1,
            total: 1,
            at: None,
            thumbnail: Some((2, 1, vec![255, 77, 128, 179, 128, 4, 8, 16])),
        },
        QueueEvent::Finished {
            item: 93,
            status: End::Done,
        },
        QueueEvent::End,
    ] {
        target.send(std::sync::Arc::new(event));
    }
    until("queue ended", || {
        std::fs::read_to_string(&log).is_ok_and(|s| s.contains("listener\tfinish\tcallback"))
    });
    let text = std::fs::read_to_string(&log).unwrap();
    let heard: Vec<_> = text
        .lines()
        .filter_map(|line| line.strip_prefix("listener\t"))
        .collect();
    assert_eq!(
        heard,
        [
            "start\tcallback\t0\t41",
            "item\tcallback\t0\t41 93",
            "log\tcallback\t0\t41 93 0 1",
            "frame\tcallback\t0\t41 93 1",
            "done\tcallback\t0\t41 93 1",
            "finish\tcallback\t0\t41"
        ]
    );
    assert!(
        text.contains("試験.bae") && text.contains("AEGP_GetJobItemID\tqueue\tstart\t0\t0 93"),
        "{text}"
    );
    for (name, value) in [
        ("GetNumJobItemRenderSettings", "1"),
        ("GetJobItemRenderSetting", "Best"),
        ("GetNumJobItemOutputModules", "2"),
        ("GetJobItemOutputModuleSetting", "RGBA"),
        ("GetJobItemOutputModuleProperty", "Movie"),
        ("GetNumJobItemOutputModuleWarnings", "1"),
        ("GetJobItemOutputModuleWarning", "Missing"),
        ("GetJobItemFrameProperty", "Frame"),
        (
            "GetJobItemFrameThumbnail",
            "2 1 8 [ff, 4d, 80, b3, 80, 04, 08, 10]",
        ),
    ] {
        assert!(
            text.lines()
                .any(|line| line.starts_with(&format!("AEGP_{name}\t"))
                    && line.contains("\t0\t")
                    && line.contains(value)),
            "{name}: {text}"
        );
    }
}

/// An effect can offer the same sort of menu item as a general plug-in.
#[test]
fn an_effect_registers_its_own_window_command() {
    let _one = alone();
    let folder = tempfile::tempdir().unwrap();
    install::install_as(folder.path(), "stays", "Menus", "Test Effect Menu");
    let path = folder.path().join(if cfg!(windows) {
        "Menus.aex"
    } else {
        "Menus.plugin"
    });
    let log = folder.path().join("log.txt");
    // SAFETY: the tests that set it wait for each other.
    unsafe { std::env::set_var("BAE_TEST_STAYS", &log) };
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    let info = runner.load(&path, 0).unwrap();
    assert_eq!(info.commands.len(), 1);
    let command = &info.commands[0];
    assert_eq!((command.name.as_str(), command.menu), ("BAE Stays", 7));
    assert!(command.enabled);
    drop(runner);
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    let stays = runner
        .stay_for_commands(&path, Some(0), 0, |_| unreachable!())
        .unwrap();
    assert!(!stays.idle, "the original runner owns idle time");
    assert_eq!(&stays.commands, &info.commands);
    let (tell, ended) = channel();
    let (tx, commands) = channel();
    let resident = Resident::new(
        runner,
        Bae {
            ended: tell,
            commands: tx,
        },
    )
    .unwrap();
    let trial = Trial {
        resident,
        ended,
        commands,
        command: command.clone(),
        log,
        _folder: folder,
    };
    trial.front(true);
    trial.resident.choose(command.id);
    if cfg!(any(windows, target_os = "macos")) {
        trial.waits_for("command 0 true");
        trial.resident.choose(command.id);
        trial.waits_for("command 0 false");
    } else {
        trial.waits_for("command 1 false");
    }
    assert_eq!(trial.calls(), 0);
}

/// The entry point can read the application before registering its hooks. A
/// script exception has its own handle, and does not break the next request.
#[test]
fn a_general_plugin_can_run_scripts_before_its_first_idle() {
    let folder = tempfile::tempdir().unwrap();
    let path = install(folder.path(), "scripts_at_start", true);
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    let mut asked = Vec::new();
    let stays = runner
        .stay_with_scripts(&path, 0, |script| {
            asked.push(script.source.clone());
            assert!(!script.can_wait);
            let result = match script.source.as_str() {
                "app.version" => Ok("26.2.1".into()),
                "throw 'error'" => Err("error".into()),
                "String(6 * 7)" => Ok("42".into()),
                _ => panic!("unexpected script"),
            };
            (result, 8)
        })
        .unwrap();
    assert_eq!(asked, ["app.version", "throw 'error'", "String(6 * 7)"]);
    assert!(!stays.idle);
    assert!(stays.commands.is_empty());
}

/// It is told that the program is AE. Called over and over while BAE is in front, and not else;
/// its scripts run in BAE; it is told when BAE ends.
#[test]
fn it_is_called_while_bae_is_in_front() {
    let _alone = alone();
    let trial = Trial::start(0);
    let program = bae_aex_host::scan::ae_program(2026);
    trial.waits_for(&format!("program {}", program.display()));
    if cfg!(windows) {
        trial.waits_for("pixels of its own true");
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(trial.calls(), 0);

    trial.front(true);
    let began = Instant::now();
    until("thirty calls", || trial.calls() >= 30);
    let took = began.elapsed();
    assert!(took > Duration::from_millis(600), "30 calls in {took:?}");
    trial.does("script 1 + 1");
    trial.waits_for("script 0 ran 1 + 1");

    trial.front(false);
    std::thread::sleep(Duration::from_millis(300));
    let calls = trial.calls();
    // (Longer than it takes to rest: BAE wakes it.)
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(trial.calls(), calls);
    trial.front(true);
    until("calls again", || trial.calls() > calls);

    // A window of the system's is open in BAE.
    trial.is(true, Vec::new(), true);
    std::thread::sleep(Duration::from_millis(300));
    let calls = trial.calls();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(trial.calls(), calls);
    trial.front(true);
    until("calls after it", || trial.calls() > calls);

    let Trial {
        resident,
        log,
        _folder,
        ..
    } = trial;
    drop(resident);
    until("its end", || {
        std::fs::read_to_string(&log).is_ok_and(|log| log.ends_with("over\n"))
    });
}

/// While it waits for BAE to run a script its windows are told what others send them: Windows
/// has a system's window that opens in BAE wait for them.
#[cfg(windows)]
#[test]
fn its_windows_hear_while_a_script_waits() {
    use windows_sys::Win32::UI::WindowsAndMessaging as ui;

    let _alone = alone();
    let trial = Trial::start(0);
    trial.front(true);
    until("the first calls", || trial.calls() > 3);
    let name = windows_sys::core::w!("BaeTestStays");
    // SAFETY: a name of a class; gives a window or null.
    let window = unsafe { ui::FindWindowW(name, std::ptr::null()) };
    assert!(!window.is_null());
    trial.does(&format!("script {SLOW}"));
    std::thread::sleep(Duration::from_millis(500));
    let calls = trial.calls();
    for _ in 0..5 {
        let (began, mut said) = (Instant::now(), 0);
        // SAFETY: a message without data to the window above, and an out value.
        let heard = unsafe {
            ui::SendMessageTimeoutW(window, ui::WM_NULL, 0, 0, ui::SMTO_NORMAL, 1000, &mut said)
        };
        assert_ne!(heard, 0);
        assert!(began.elapsed() < Duration::from_millis(300));
    }
    assert_eq!(trial.calls(), calls, "it waited no longer");
    trial.waits_for(&format!("script 0 ran {SLOW}"));
}

/// A command of its in the menus runs when the user chooses it, and shows its panel; BAE
/// hears that it is checked then. The same again hides it.
#[test]
fn its_command_shows_its_panel() {
    let _alone = alone();
    let trial = Trial::start(0);
    trial.front(true);
    // (Without windows, on Linux, it is an error and nothing shows.)
    let windows = cfg!(any(target_os = "macos", windows));
    let id = trial.command.id;
    trial.resident.choose(id);
    if !windows {
        return trial.waits_for("command 1 false");
    }
    trial.waits_for("panel 7 true");
    trial.waits_for("command 0 true");
    trial.resident.choose(id);
    trial.waits_for("command 0 false");
    let told: Vec<MenuCommand> = trial.commands.try_iter().flatten().collect();
    assert!(
        told.iter().any(|c| c.id == id && c.enabled && c.checked),
        "{told:?}"
    );
}

/// One that crashes is gone, and BAE is told once.
#[test]
fn a_crash_ends_it() {
    let _alone = alone();
    let trial = Trial::start(0);
    trial.front(true);
    trial.does("crash");
    let why = trial.ended.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(why.contains("crashed"), "{why}");
    trial.front(true);
    assert!(trial.ended.recv_timeout(Duration::from_secs(1)).is_err());
}

/// A window it opens is in front of BAE's and gets what is typed, and BAE's is in front again
/// when it is gone. What BAE's windows know of the keys stays as it is meanwhile: Windows has
/// one table for both once that window is there. (On the desktop, with real keys.)
#[cfg(windows)]
#[test]
fn its_window_gets_the_keys() {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse as keys;
    use windows_sys::Win32::UI::WindowsAndMessaging as ui;

    /// To BAE's thread: a key nobody presses is down for it; whether it still is.
    const DOWN: u32 = ui::WM_APP;
    const STILL: u32 = ui::WM_APP + 1;

    fn key(key: u16, up: bool) {
        // SAFETY: one key, as the call wants it.
        unsafe {
            let mut input: keys::INPUT = std::mem::zeroed();
            input.r#type = keys::INPUT_KEYBOARD;
            input.Anonymous.ki.wVk = key;
            input.Anonymous.ki.dwFlags = if up { keys::KEYEVENTF_KEYUP } else { 0 };
            keys::SendInput(1, &input, size_of::<keys::INPUT>() as i32);
        }
    }

    fn press(it: u16) {
        key(it, false);
        key(it, true);
    }

    fn front() -> HWND {
        // SAFETY: gives a window or null.
        unsafe { ui::GetForegroundWindow() }
    }

    let _alone = alone();
    // BAE's main window, on a thread that looks after it.
    let (made, main) = channel();
    let (says, said) = channel();
    std::thread::spawn(move || {
        // SAFETY: a window of a class of Windows' own, and this thread's messages.
        unsafe {
            let none = std::ptr::null_mut();
            let window = ui::CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                windows_sys::core::w!("BAE"),
                ui::WS_OVERLAPPEDWINDOW | ui::WS_VISIBLE,
                50,
                50,
                600,
                400,
                none,
                none,
                none,
                std::ptr::null(),
            );
            made.send(window as usize).unwrap();
            let mut message = std::mem::zeroed();
            while ui::GetMessageW(&mut message, none, 0, 0) > 0 {
                if message.message == DOWN {
                    let mut all = [0; 256];
                    keys::GetKeyboardState(all.as_mut_ptr());
                    all[usize::from(keys::VK_F24)] = 0x80;
                    keys::SetKeyboardState(all.as_ptr());
                }
                if message.message == STILL {
                    let down = keys::GetKeyState(i32::from(keys::VK_F24)) < 0;
                    says.send(down).unwrap();
                }
                ui::DispatchMessageW(&message);
            }
        }
    });
    let main = main.recv().unwrap();
    // (Who has pressed a key last may come to the front.)
    until("BAE's window in front", || {
        press(keys::VK_F15);
        // SAFETY: the window above.
        unsafe { ui::SetForegroundWindow(main as HWND) };
        front() as usize == main
    });

    let trial = Trial::start(main);
    // (What BAE's window says each time it gets or loses the front.)
    let tell = || trial.front(front() as usize == main);
    tell();
    until("the first calls", || trial.calls() > 3);
    let lines = trial.lines();
    let popups: Vec<_> = lines
        .iter()
        .filter_map(|s| s.strip_prefix("hidden "))
        .collect();
    let [popup] = popups.as_slice() else {
        panic!("{lines:?}")
    };
    let hidden = popup.parse::<usize>().unwrap() as HWND;
    // SAFETY: the popup reported by our plug-in and its owner.
    let check_hidden = || unsafe {
        assert_eq!(ui::GetWindow(hidden, ui::GW_OWNER) as usize, main);
        assert_eq!(ui::IsWindowVisible(hidden), 0);
    };
    check_hidden();
    // SAFETY: a message without data, to the window above.
    let ask = |what| unsafe { ui::PostMessageW(main as HWND, what, 0, 0) };
    ask(DOWN);
    let calls = trial.calls();
    until("ten more calls", || trial.calls() > calls + 10);
    ask(STILL);
    let down = said.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(down, "BAE's keys were changed");
    // (As long as a finger is on them: the plug-in looks thirty times a second.)
    let hold = || {
        key(keys::VK_CONTROL, false);
        key(keys::VK_SPACE, false);
        std::thread::sleep(Duration::from_millis(100));
        key(keys::VK_SPACE, true);
        key(keys::VK_CONTROL, true);
    };
    // What BAE keeps for itself it does not see, however often it looks; then it does again.
    let ctrl_space = Keys {
        ctrl: true,
        key: "Space".into(),
        ..Keys::default()
    };
    trial.front_with(true, vec![ctrl_space]);
    std::thread::sleep(Duration::from_millis(100));
    let calls = trial.calls();
    for _ in 0..5 {
        hold();
    }
    until("calls after the keys", || trial.calls() > calls + 20);
    let lines = trial.lines();
    assert!(!lines.iter().any(|line| line == "window"), "{lines:?}");
    // With other keys for BAE's own both have theirs.
    let shift_space = Keys {
        shift: true,
        key: "Space".into(),
        ..Keys::default()
    };
    trial.front_with(true, vec![shift_space]);
    std::thread::sleep(Duration::from_millis(100));
    hold();
    trial.waits_for("window");
    until("the plug-in's window in front", || {
        tell();
        let mut process = 0;
        // SAFETY: a window or null, and an out value.
        unsafe { ui::GetWindowThreadProcessId(front(), &mut process) };
        process == trial.resident.process()
    });
    tell();
    check_hidden();
    assert_ne!(front(), hidden);
    // (Longer than it takes to rest where nobody is in front.)
    std::thread::sleep(Duration::from_millis(1500));
    let calls = trial.calls();
    until("calls meanwhile", || trial.calls() > calls + 5);
    for key in [keys::VK_G, keys::VK_L, keys::VK_RETURN] {
        press(key);
    }
    for key in ["key 'g'", "key 'l'", "key '\\r'", "closed"] {
        trial.waits_for(key);
    }
    until("BAE's window in front again", || {
        tell();
        front() as usize == main
    });
    check_hidden();
}
