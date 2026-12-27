//! `bae-cli`: BAE without a window, for agents. MCP (stdin/stdout) and the command line
//! (`render`, `pack`, `export-json`, `plugin`, `gpu-info`) with the arguments of `bae`.
//!
//! Assembly only, like `bae`: what it does is in `bae-commands` and `bae-host`
//! (docs/headless.md).

use std::process::ExitCode;
use std::sync::Arc;

use bae_app::{App, AppBuilder};
use bae_platform::cli::{self, CliSubcommand, Invocation};
use bae_platform::crash::{self, CrashConfig};
use bae_platform::logging::{self, LogOptions};
use bae_platform::{AppDirs, BINARY_NAME};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(windows)]
    if let [flag, directory] = args.as_slice()
        && flag == "--bake-fxc"
    {
        return bake_fxc(std::path::Path::new(directory));
    }
    if let Some(done) = bae_update::step_if_asked(&this_product()) {
        return done;
    }
    if args == ["plugin", "runner"] {
        return bae_plugin::native::runner_main();
    }
    let dirs = match AppDirs::resolve() {
        Ok(dirs) => dirs,
        Err(error) => {
            eprintln!("{BINARY_NAME}: {error}");
            return ExitCode::FAILURE;
        }
    };
    // Where footage is on this computer, which projects do not say.
    bae_model::asset::keep_in(&dirs.state.join("footage-places"));
    let mut builder = AppBuilder::new();
    builder.insert_resource(dirs.clone());
    bae_commands::add_engine(&mut builder);
    builder.add_module(bae_commands::WindowlessModule);
    builder.add_module(bae_update::UpdateCliModule(this_product));
    run(builder.build(), dirs)
}

/// What `bae-cli update` brings up to date: this program's own packages
/// (tools/headless/package.py), beside BAE's on the same page.
fn this_product() -> bae_update::Product {
    let system = match (cfg!(windows), std::env::consts::ARCH) {
        (true, _) => "windows-x64",
        (false, "aarch64") => "macos-arm64",
        (false, _) => "macos-x86_64",
    };
    bae_update::Product {
        name: "BAE-CLI".into(),
        package: format!("BAE-CLI-{{version}}-{system}.zip"),
        inside: Some("BAE-CLI".into()),
        program: "bae-cli".into(),
        ..bae_update::Product::bae(bae_platform::VERSION)
    }
}

fn run(mut app: App, dirs: AppDirs) -> ExitCode {
    let registry = app.registry::<CliSubcommand>();
    let invocation = match cli::parse(std::env::args_os(), &registry) {
        Ok(invocation) => invocation,
        Err(error) => {
            // `--help` / `--version` are "errors" that print to stdout and exit 0.
            let _ = error.print();
            return match error.use_stderr() {
                true => ExitCode::from(2),
                false => ExitCode::SUCCESS,
            };
        }
    };
    let global = invocation.global().clone();
    let dirs_ok = dirs.create_all();
    // Results go to stdout; stderr is quiet unless asked.
    let quiet =
        std::env::var_os(logging::LOG_ENV).is_none() && std::env::var_os("RUST_LOG").is_none();
    let _log_guard = logging::init(&LogOptions {
        filter: global
            .log
            .clone()
            .or_else(|| quiet.then(|| "warn".to_owned())),
        ..LogOptions::default()
    })
    .inspect_err(|error| eprintln!("{BINARY_NAME}: logging disabled: {error}"))
    .ok();
    if let Err(error) = dirs_ok {
        tracing::warn!("cannot create application directories: {error}");
    }
    crash::install(CrashConfig {
        build: env!("BAE_BUILD_SHA").to_owned(),
        ..CrashConfig::new(dirs.crash_reports.clone())
    });
    // (Kept to the end: the scripts' desktop holds it weakly.)
    let prefs = Arc::new(bae_host::prefs::open(&dirs));
    if let Some(desktop) = app.resource::<bae_host::script_services::Desktop>() {
        desktop.use_preferences(&prefs);
    }
    bae_host::prefs::apply(&prefs);
    if !global.safe_mode && cli::loads_plugins(&invocation, &registry) {
        bae_plugin::load_installed(&app);
        bae_aex::load_installed(&mut app, true);
    }
    bae_host::installed_effects::configure(&mut app, Default::default());
    bae_host::language::init_from_env();
    match invocation {
        Invocation::Subcommand {
            name,
            matches,
            global,
        } => cli::dispatch(&mut app, &name, &matches, &global),
        Invocation::Headless(global) | Invocation::Gui(global) => look_at(&global.open),
    }
}

/// `bae-cli <project>`: whether it opens, and what is in it.
fn look_at(projects: &[std::path::PathBuf]) -> ExitCode {
    let Some(path) = projects.first() else {
        eprintln!("{BINARY_NAME}: no window in this version; see --help");
        return ExitCode::from(2);
    };
    match bae_commands::windowless::open_named(path) {
        Ok(opened) => {
            let stage = &opened.project.stage;
            println!(
                "opened {}: {} sublayer(s), {} prim(s)",
                path.display(),
                stage.layer_stack().len(),
                stage.sublayers().map(|l| l.len()).sum::<usize>()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{BINARY_NAME}: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The shaders this program draws with, compiled by the packaging machine.
#[cfg(windows)]
fn bake_fxc(directory: &std::path::Path) -> ExitCode {
    use bae_gpu::WarmUp;
    let build = || -> anyhow::Result<()> {
        bae_gpu::bake_fxc_into(directory.to_owned());
        let gpu = bae_gpu::GpuContext::new_headless(bae_gpu::GpuContextDescriptor {
            load_edge_texels: Some(false),
            ..Default::default()
        })?;
        bae_render::CompositorWarmUp::Full
            .run(&gpu)
            .map_err(anyhow::Error::msg)?;
        bae_vector::render::VelloRenderer::prepare_distribution(&gpu)?;
        let effects = bae_effects::prepare_distribution(&gpu);
        bae_aex::gpu_frame::FramePasses::get(&gpu);
        effects?;
        let errors = gpu.uncaptured_error_count();
        anyhow::ensure!(errors == 0, "{errors} GPU errors");
        Ok(())
    };
    match build() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Windows shader packaging: {err}");
            ExitCode::FAILURE
        }
    }
}
