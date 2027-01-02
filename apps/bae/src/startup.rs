//! Process startup: command line, directories, logging, crash reports, then the
//! GUI, headless runner or a subcommand.

use std::process::ExitCode;

use bae_app::App;
use bae_platform::cli::{self, CliSubcommand, Invocation};
use bae_platform::crash::{self, CrashConfig};
use bae_platform::logging::{self, LogOptions};
use bae_platform::{AppDirs, console};

/// Runs the assembled application and returns the process exit code.
pub fn run(mut app: App, dirs: AppDirs) -> ExitCode {
    // Windows GUI-subsystem binary started from a terminal: reconnect stdio.
    console::attach_parent_console();
    bae_plugin::data::set_reader(bae_ui_motion::data::read);

    let registry = app.registry::<CliSubcommand>();
    let invocation = match cli::parse(std::env::args_os(), &registry) {
        Ok(invocation) => invocation,
        Err(error) => {
            // `--help` / `--version` are "errors" that print to stdout and exit 0.
            let _ = error.print();
            return if error.use_stderr() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            };
        }
    };
    if let Invocation::Subcommand { name, matches, .. } = &invocation
        && name == "plugin"
        && matches.subcommand_name() == Some("runner")
    {
        return bae_plugin::native::runner_main();
    }
    let global = invocation.global().clone();
    let is_subcommand = matches!(invocation, Invocation::Subcommand { .. });

    // Sample before cache cleanup or plug-in discovery can delay startup.
    let recover_skin = (matches!(invocation, Invocation::Gui(_)) && global.smoke_test.is_none())
        .then(RecoverSkin::sample);
    let dirs_ok = dirs.create_all();

    // Subcommands print results on stdout; keep stderr quiet unless asked, and do
    // not litter the log directory with one file per `bae gpu-info`.
    let quiet_default = is_subcommand
        && std::env::var_os(logging::LOG_ENV).is_none()
        && std::env::var_os("RUST_LOG").is_none();
    let log_options = LogOptions {
        filter: global
            .log
            .clone()
            .or_else(|| quiet_default.then(|| "warn".to_owned())),
        file_dir: (!is_subcommand && dirs_ok.is_ok()).then(|| dirs.logs.clone()),
        ..LogOptions::default()
    };
    let _log_guard = match logging::init(&log_options) {
        Ok(guard) => Some(guard),
        Err(error) => {
            eprintln!("{}: logging disabled: {error}", bae_platform::BINARY_NAME);
            None
        }
    };
    if let Err(error) = dirs_ok {
        tracing::warn!("cannot create application directories: {error}");
    }
    tracing::info!("{}", bae_platform::version_line());

    crash::install(CrashConfig {
        build: env!("BAE_BUILD_SHA").to_owned(),
        ..CrashConfig::new(dirs.crash_reports.clone())
    });
    if !is_subcommand {
        crate::session::begin(&dirs);
        dirs.delete_old_caches();
    }
    if !is_subcommand && let Some(report) = crash::take_previous_crash(&dirs.crash_reports) {
        tracing::warn!("the previous session crashed; report: {}", report.display());
        app.insert_resource(crate::emergency::PreviousCrash {
            copy: crate::emergency::recovery_copy(&report),
            card: crate::emergency::card_was_gone(&report),
        });
    }
    if !is_subcommand {
        let plugged = plugged_presets(&app);
        bae_ui_motion::register_preset_index(
            &mut app,
            dirs.data.join("Presets"),
            Box::new(|| {
                let folders = bae_aex::preset_folders(&bae_aex::added_folders());
                folders.into_iter().map(|(_, folder)| folder).collect()
            }),
            plugged,
            #[cfg(windows)]
            crate::shell::preset_shortcut,
            #[cfg(not(windows))]
            |_| None,
        );
        let tools = plugged_tools(&app);
        app.insert_resource(tools);
        bae_ui_motion::register_preset_writer(
            &mut app,
            std::sync::Arc::new(bae_host::aep::write_preset),
        );
        app.insert_resource(bae_ui_motion::import::RecentFootage::load(
            dirs.state_file("recent-footage.json"),
            crate::recent::KEPT,
        ));
        bae_ui_motion::register_recent_presets(&mut app, dirs.state_file("recent-presets.json"));
        bae_ui_motion::register_quick_apply(&mut app, dirs.state_file("quick-apply.json"));
        bae_ui_motion::register_frame_gallery(&app, dirs.state_file("frames"));
    }
    let prefs = std::sync::Arc::new(if global.smoke_test.is_some() {
        bae_prefs::PrefsStore::default()
    } else {
        let (store, fresh) = bae_host::prefs::open_for_launch(&dirs);
        if fresh && matches!(invocation, Invocation::Gui(_)) {
            app.insert_resource(FreshPreferences);
        }
        store
    });
    if let Some(sample) = &recover_skin {
        app.insert_resource(sample.clone());
    }
    // Scripts run from the menus, `bae --headless` and MCP all write files
    // only with "Allow Scripts to Write Files and Access Network".
    if let Some(desktop) = app.resource::<bae_ui_motion::script_services::Desktop>() {
        desktop.use_preferences(&prefs);
    }
    bae_host::prefs::apply(&prefs);
    {
        let render = matches!(&invocation, Invocation::Subcommand {name,..} if name=="render");
        let agent = bae_ui_motion::AgentCopies::default();
        app.insert_resource(agent.clone());
        fn progress(n: usize) {
            eprintln!(
                "{}",
                crate::i18n::tr("Copying originals, {n} left").replace("{n}", &n.to_string())
            );
        }
        let announce = matches!(
            &invocation,
            Invocation::Subcommand { name, matches, .. }
                if name == "render" && !matches.get_flag("quiet")
        );
        let prefs = prefs.clone();
        let dirs = dirs.clone();
        app.insert_resource(bae_render::PrepareOriginals(std::sync::Arc::new(
            move |stage, span, files| {
                if !render && agent.active(stage, files) {
                    return Ok(());
                }
                let Some(path) = files.location() else {
                    return Ok(());
                };
                let Ok(path) = std::path::absolute(path) else {
                    return Ok(());
                };
                if !render {
                    agent.prepare(
                        stage,
                        &path,
                        &prefs.current().preview_cache_dir(&dirs.cache),
                        files,
                    );
                    return Ok(());
                }
                bae_ui_motion::Mounted::with_cache(
                    &path,
                    &dirs,
                    crate::shell::network::current,
                    &prefs.current().preview_cache_dir(&dirs.cache),
                )
                .prepare_saved(stage, span, files, announce.then_some(progress))
            },
        )));
    }
    if !is_subcommand {
        crate::i18n::init_for_plugins(prefs.current().str(bae_prefs::keys::LANGUAGE));
    }
    if global.smoke_test.is_none() {
        crate::graphics_card::choose(&mut app, &dirs, &prefs, !is_subcommand);
    }

    // Installed plugins (user, system, bundled, BAE_PLUGIN_PATH) and the AE
    // plug-ins installed for After Effects (in the background); problems are
    // logged. Not for subcommands that do not use them (`gpu-info`): a plugin
    // that hangs when read must not hold them up.
    let added = crate::folders::added(&prefs.current());
    let menus = app.resource::<bae_ui_motion::scripts::ScriptMenus>();
    let menus = menus.filter(|_| !is_subcommand).cloned();
    crate::folders::begin(
        menus,
        dirs.clone(),
        added,
        prefs.current().str(bae_prefs::keys::AE_VERSION),
    );
    let mut withdrawn = Vec::new();
    if !global.safe_mode && cli::loads_plugins(&invocation, &registry) {
        if let Some(runtime) = app.resource::<bae_plugin::PluginRuntime>() {
            let market = bae_market::Market::new(&dirs, bae_market::Source::bae());
            withdrawn = market.before_loading(runtime);
        }
        bae_plugin::load_installed(&app);
        if let Some(runtime) = app.resource::<bae_plugin::PluginRuntime>() {
            bae_text::set_plugged_fonts(runtime.fonts());
            bae_aex::set_plugged_folders(runtime.ae_plugins());
        }
        let reading = match cli::asks_for_plugins(&invocation, &registry) {
            true => bae_aex::Reading::AsAsked,
            false if is_subcommand => bae_aex::Reading::First,
            false => bae_aex::Reading::InBackground,
        };
        bae_aex::load_installed(&mut app, reading);
    }
    if !is_subcommand {
        let runtime = app.resource::<bae_plugin::PluginRuntime>().cloned();
        let runtime = runtime.filter(|_| !global.safe_mode);
        let presets = bae_ui_motion::presets_changed(app.resources());
        if let Some(runtime) = &runtime {
            crate::skins::from_plug_ins(runtime);
        }
        let skins = (runtime.clone(), prefs.clone());
        let scripts = runtime.clone();
        let menus = app
            .resource::<bae_ui_motion::scripts::ScriptMenus>()
            .cloned();
        let update_scripts =
            move || {
                if let (Some(menus), Some(runtime)) = (&menus, &scripts) {
                    let scripts = runtime.ae_scripts().into_iter().map(|file| {
                        bae_ui_motion::scripts::Plugged {
                            id: format!("{}/{}", file.plugin, file.id),
                            name: file.name,
                            path: file.path,
                            panel: file.panel,
                        }
                    });
                    menus.set_plugged(scripts.collect());
                }
            };
        update_scripts();
        let data_runtime = runtime.clone();
        let spaces = app.registry::<bae_ui::WorkspacePreset>();
        let maps = app.registry::<bae_ui::Keymap>();
        let data_prefs = prefs.clone();
        let update_data = move || {
            if let Some(runtime) = &data_runtime {
                let mut entries = Vec::new();
                runtime.with_host(|host| {
                    for plugin in host
                        .plugins()
                        .filter(|p| p.scope != bae_plugin::Scope::Project)
                    {
                        let pkg = &plugin.package;
                        let Some(root) = &pkg.root else { continue };
                        for (d, payload) in pkg.manifest.data.iter().zip(&pkg.data) {
                            entries.push(bae_ui::data::Entry {
                                id: format!("{}{}.{}", bae_ui::data::PREFIX, pkg.id(), d.id),
                                kind: d.kind.clone(),
                                name: pkg
                                    .locale
                                    .get(&["data", &d.id, "name"])
                                    .unwrap_or(&d.name)
                                    .to_owned(),
                                category: d.category.clone().unwrap_or_default(),
                                path: root.join(&d.file),
                                payload: payload.clone(),
                            });
                        }
                    }
                });
                bae_ui_motion::data::publish(entries, &spaces, &maps, &data_prefs);
            }
        };
        update_data();
        let extensions = runtime.clone();
        let finder = app
            .resource::<std::sync::Arc<crate::cep::Finder>>()
            .cloned();
        let update_extensions = move || {
            if let (Some(finder), Some(runtime)) = (&finder, &extensions) {
                finder.set_plugged(runtime.ae_extensions());
            }
        };
        update_extensions();
        let fonts = runtime.clone();
        let brought = runtime.clone();
        let again = app.resource::<bae_aex::Again>().cloned();
        let market =
            bae_ui_market::Service::start(&dirs, bae_market::Source::bae(), runtime, move |what| {
                if what == bae_ui_market::Changed::PlugIns {
                    presets();
                    if let Some(runtime) = &fonts
                        && bae_text::set_plugged_fonts(runtime.fonts())
                    {
                        bae_ui_motion::installed_fonts_changed();
                    }
                    update_extensions();
                    update_scripts();
                    update_data();
                    if let (Some(runtime), prefs) = &skins {
                        crate::skins::from_plug_ins(runtime);
                        if !recover_skin.as_ref().is_some_and(RecoverSkin::held) {
                            bae_ui::settings::apply(&prefs.current());
                        }
                    }
                    if let Some(runtime) = &brought
                        && bae_aex::set_plugged_folders(runtime.ae_plugins())
                        && let Some(again) = again.clone()
                    {
                        let thread = std::thread::Builder::new().name("bae-plugged".into());
                        if let Err(error) = thread.spawn(move || again.search()) {
                            tracing::warn!("could not refresh installed AE plug-ins: {error}");
                        }
                    }
                }
                bae_gpu::warm_up::request_redraw();
            });
        market.show_withdrawn(&withdrawn);
        app.insert_resource(
            market.clone() as std::sync::Arc<dyn bae_ui::panel::reopen::PanelChecks>
        );
        crate::folders::connect(&app, &market);
        app.insert_resource(market);
    }
    let packages = app
        .resource::<bae_plugin::PluginRuntime>()
        .map(|runtime| {
            runtime.with_host(|host| {
                host.plugins()
                    .filter_map(|plugin| {
                        Some((plugin.id().to_owned(), plugin.package.root.clone()?))
                    })
                    .collect()
            })
        })
        .unwrap_or_default();
    bae_ui_motion::effects::manager::configure(&mut app, packages);

    // Messages of subcommands (e.g. why `bae export-json` cannot open a file)
    // follow the UI language too.
    crate::i18n::init_from_env();
    match invocation {
        Invocation::Subcommand {
            name,
            matches,
            global,
        } => cli::dispatch(&mut app, &name, &matches, &global),
        Invocation::Headless(global) => crate::headless::run(&mut app, &global),
        Invocation::Gui(global) => crate::shell::run(app, &global, prefs),
    }
}

/// The scripts and project templates of the loaded plug-ins: who looks for one among the effects is
/// told where it is.
fn plugged_tools(app: &App) -> bae_ui_motion::effects::PluggedTools {
    use bae_ui::{Invocation, tr};
    use bae_ui_motion::effects::PluggedTool;
    let runtime = app.resource::<bae_plugin::PluginRuntime>().cloned();
    let at = |what: &str, menu: &str| {
        let way: Vec<&str> = menu.split('/').map(tr).collect();
        tr(what).replace("{place}", &way.join(" > "))
    };
    let find = move || {
        let Some(runtime) = &runtime else {
            return Vec::new();
        };
        let scripts = runtime.scripts().into_iter().map(|script| {
            let title = script.info.title.to_string();
            let zh = script.name_zh.unwrap_or_default();
            let chinese = bae_ui::i18n::lang() == bae_ui::i18n::Lang::Zh && !zh.is_empty();
            PluggedTool {
                find: format!("{title}\n{zh}"),
                name: if chinese { zh } else { title },
                place: at("Script: {place}", bae_plugin::scripts::MENU),
                button: tr("Run").to_owned(),
                does: Invocation::new(script.info.id.to_string()),
            }
        });
        let templates = runtime.templates().into_iter().map(|template| {
            let name = template.name.clone();
            PluggedTool {
                find: format!("{}\n{name}", template.name),
                name,
                place: at("Project template: {place}", "File/New/From Template"),
                button: tr("New Project from It").to_owned(),
                does: Invocation::with_params(
                    bae_ui::action::ids::NEW_PROJECT,
                    serde_json::json!({ "template": template.path }),
                ),
            }
        });
        let off = runtime.with_host(|host| host.switched_off().to_vec());
        let off = off.into_iter().map(|effect| {
            let zh = effect.name_zh.unwrap_or_default();
            let chinese = bae_ui::i18n::lang() == bae_ui::i18n::Lang::Zh && !zh.is_empty();
            let mut market = Invocation::plugin_market();
            market.params["search"] = effect.name.as_str().into();
            PluggedTool {
                find: format!("{}\n{zh}", effect.name),
                name: if chinese { zh } else { effect.name },
                place: tr("Too slow for this graphics card, switched off").to_owned(),
                button: tr("Plug-in Market...").to_owned(),
                does: market,
            }
        });
        scripts.chain(templates).chain(off).collect()
    };
    bae_ui_motion::effects::PluggedTools(Box::new(find))
}

/// The animation presets of the loaded plug-ins, by the names the user knows them by.
fn plugged_presets(app: &App) -> bae_ui_motion::FindPlugged {
    let runtime = app.resource::<bae_plugin::PluginRuntime>().cloned();
    Box::new(move || {
        let files = runtime.iter().flat_map(|r| r.presets());
        let presets = files.map(|f| bae_ui_motion::PluggedPreset {
            also: format!("{}\n{}", f.name, f.plugin_name),
            plugin: f.plugin_name,
            name: f.name,
            path: f.path,
        });
        presets.collect()
    })
}

#[cfg(target_os = "macos")]
fn shift_down() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }
    // kCGEventSourceStateCombinedSessionState and kCGEventFlagMaskShift.
    // SAFETY: this reads the current flags and takes no pointers.
    unsafe { CGEventSourceFlagsState(0) & (1 << 17) != 0 }
}

#[cfg(windows)]
fn shift_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    // SAFETY: VK_SHIFT is a valid virtual key. No pointers or handles.
    unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) < 0 }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn shift_down() -> bool {
    false
}

#[cfg(target_os = "macos")]
type ShiftRead = Box<dyn FnOnce() -> bool + Send + Sync>;

/// One launch sample, shared by the shell and subsequent market callbacks.
#[derive(Clone)]
pub(crate) struct RecoverSkin {
    #[cfg(target_os = "macos")]
    result: std::sync::Arc<std::sync::LazyLock<bool, ShiftRead>>,
    #[cfg(not(target_os = "macos"))]
    result: bool,
}

impl RecoverSkin {
    #[cfg(target_os = "macos")]
    fn sample() -> Self {
        // The first CoreGraphics call connects to WindowServer. Overlap it
        // with logging and preference loading, then join before AppKit starts.
        let worker = std::thread::Builder::new()
            .name("bae-shift".into())
            .spawn(shift_down);
        Self::from_worker(worker, shift_down)
    }

    #[cfg(target_os = "macos")]
    fn from_worker(
        worker: std::io::Result<std::thread::JoinHandle<bool>>,
        read: fn() -> bool,
    ) -> Self {
        let finish: ShiftRead = match worker {
            Ok(worker) => Box::new(move || worker.join().unwrap_or_else(|_| read())),
            Err(_) => {
                let pressed = read();
                Box::new(move || pressed)
            }
        };
        Self {
            result: std::sync::Arc::new(std::sync::LazyLock::new(finish)),
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn sample() -> Self {
        Self {
            result: shift_down(),
        }
    }

    pub(crate) fn held(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            **self.result
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.result
        }
    }
}

pub(crate) struct FreshPreferences;
