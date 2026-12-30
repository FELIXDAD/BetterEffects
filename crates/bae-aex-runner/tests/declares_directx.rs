//! DirectX device selection and the generated compatibility table must agree.

mod install;

#[test]
fn directx_requires_the_plugin_flag_and_enabled_gpu_rendering() {
    let dir = tempfile::tempdir().unwrap();
    install::install_as(dir.path(), "declares_directx", "Flag", "BAE Flag");
    let file = if cfg!(windows) {
        "Flag.aex"
    } else {
        "Flag.plugin"
    };
    for (enabled, declared) in [(true, false), (true, true), (false, true)] {
        let mut cmd = std::process::Command::new(install::RUNNER);
        cmd.arg("try")
            .arg(dir.path().join(file))
            .env("BAE_AEX_SOFTWARE_DIRECTX", "1")
            .env_remove("BAE_AEX_GPU")
            .env_remove("BAE_TEST_DIRECTX");
        if enabled {
            cmd.env("BAE_AEX_GPU", "1");
        }
        if declared {
            cmd.env("BAE_TEST_DIRECTX", "1");
        }
        let output = cmd.output().unwrap();
        let log = String::from_utf8_lossy(&output.stderr);
        let frames = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{frames}\n{log}");
        assert!(frames.contains("Float"), "{frames}\n{log}");
        for id in 1..=2 {
            assert!(
                log.contains(&format!("layer {id} 0 64x64 solid 0")),
                "{frames}\n{log}"
            );
        }
        assert_eq!(log.matches("rendered on CPU").count(), 2, "{frames}\n{log}");
        assert_eq!(
            log.matches("offered DirectX").count(),
            usize::from(cfg!(windows) && enabled && declared),
            "{enabled} {declared}\n{frames}\n{log}"
        );
    }
    let table = include_str!("../../../docs/reference/ae/plugin-interface.tsv");
    for (name, status) in [
        ("PF_OutFlag2_SUPPORTS_DIRECTX_RENDERING", "做了"),
        ("PF_ParamFlag_LAYER_PARAM_IS_TRACKMATTE", "一半"),
    ] {
        let row = table
            .lines()
            .find(|line| line.split('\t').nth(3) == Some(name))
            .unwrap();
        assert_eq!(row.split('\t').nth(4), Some(status), "{row}");
    }
}
