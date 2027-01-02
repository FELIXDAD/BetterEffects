//! DirectX device selection and the generated compatibility table must agree.

mod install;

#[test]
fn each_frame_chooses_between_smart_render_and_gpu() {
    let dir = tempfile::tempdir().unwrap();
    install::install_as(dir.path(), "declares_directx", "Smart", "BAE Smart");
    let file = if cfg!(windows) {
        "Smart.aex"
    } else {
        "Smart.plugin"
    };
    for frame in [false, true] {
        let mut cmd = std::process::Command::new(install::RUNNER);
        cmd.arg("try")
            .arg(dir.path().join(file))
            .env("BAE_AEX_SOFTWARE_DIRECTX", "1")
            .env("BAE_AEX_GPU", "1")
            .env("BAE_TEST_DIRECTX", "1")
            .env("BAE_TEST_ACCEPT_DIRECTX", "1")
            .env_remove("BAE_TEST_FRAME_ON_GPU");
        if frame {
            cmd.env("BAE_TEST_FRAME_ON_GPU", "1");
        }
        let output = cmd.output().unwrap();
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        let gpu = usize::from(cfg!(windows) && frame);
        assert_eq!(log.matches("rendered on CPU").count(), 2 - gpu, "{log}");
        assert_eq!(log.matches("rendered on DirectX").count(), gpu, "{log}");
    }
    let table = include_str!("../../../docs/reference/ae/plugin-interface.tsv");
    let row = table
        .lines()
        .find(|line| line.split('\t').nth(3) == Some("PF_Cmd_SMART_RENDER_GPU"))
        .unwrap();
    assert!(
        row.contains("DirectX 12") && !row.contains("DirectX 12、OpenCL 没有"),
        "{row}"
    );
}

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
            .env_remove("BAE_TEST_ACCEPT_DIRECTX")
            .env_remove("BAE_TEST_FRAME_ON_GPU")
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
        if cfg!(target_os = "macos") && enabled && !log.contains("no GPU for plug-ins") {
            assert_eq!(log.matches("declined Metal").count(), 1, "{log}");
        }
        assert_eq!(log.matches("rendered on CPU").count(), 2, "{frames}\n{log}");
        assert_eq!(
            log.matches("offered DirectX").count(),
            usize::from(cfg!(windows) && enabled && declared),
            "{enabled} {declared}\n{frames}\n{log}"
        );
    }
    let table = include_str!("../../../docs/reference/ae/plugin-interface.tsv");
    let row = table
        .lines()
        .find(|line| line.split('\t').nth(3) == Some("PF_OutFlag2_SUPPORTS_DIRECTX_RENDERING"))
        .unwrap();
    assert_eq!(row.split('\t').nth(4), Some("做了"), "{row}");
}

#[test]
#[ignore = "requires an installed OpenCL implementation"]
fn opencl_effect_accepts_a_device_and_chooses_each_frame() {
    let dir = tempfile::tempdir().unwrap();
    install::install_as(dir.path(), "declares_directx", "Compute", "BAE Compute");
    let file = if cfg!(windows) {
        "Compute.aex"
    } else {
        "Compute.plugin"
    };
    for (accept, frame) in [(false, true), (true, false), (true, true)] {
        let mut cmd = std::process::Command::new(install::RUNNER);
        cmd.arg("try")
            .arg(dir.path().join(file))
            .env("BAE_AEX_GPU", "1")
            .env("BAE_AEX_SOFTWARE_OPENCL", "1")
            .env_remove("BAE_TEST_DIRECTX")
            .env_remove("BAE_TEST_FRAME_ON_GPU")
            .env_remove("BAE_TEST_ACCEPT_OPENCL");
        if accept {
            cmd.env("BAE_TEST_ACCEPT_OPENCL", "1");
        }
        if frame {
            cmd.env("BAE_TEST_FRAME_ON_GPU", "1");
        }
        let output = cmd.output().unwrap();
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        assert_eq!(log.matches("offered OpenCL").count(), 1, "{log}");
        let gpu = usize::from(accept && frame);
        assert_eq!(log.matches("rendered on CPU").count(), 2 - gpu, "{log}");
        assert_eq!(log.matches("rendered on OpenCL").count(), gpu, "{log}");
    }
}
