//! The preview installs each domain once. Switching only changes the workbench.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    bae_shell::main(bae_shell::Program {
        product: &bae_platform::SUITE,
        modules: |app| {
            bae_ui::suite::install(
                app,
                bae_ui::suite::Suite {
                    import: |resources, path| match bae_ui::suite::face_for(&path) {
                        "draw" => bae_ui_draw::open_document(resources, path),
                        "photo" => bae_ui_photo::open_document(resources, path),
                        "blend" => bae_ui_motion::blend::open(resources, path),
                        _ => {}
                    },
                    reduce_motion: false,
                    viewport: bae_ui_motion::blend::viewport,
                },
            );
            app.add_module(bae_ui_motion::MotionUiModule);
            app.add_module(bae_ui_draw::DrawUiModule);
            app.add_module(bae_ui_edit::EditUiModule);
            app.add_module(bae_ui_photo::PhotoUiModule);
            bae_shell::photo_source(app, bae_ui_photo::footage);
        },
    })
}
