fn main() {
    use after_effects_sys as ae;
    println!("{} {} {} {}",ae::PF_OutFlag_CUSTOM_UI,ae::PF_OutFlag_DEEP_COLOR_AWARE,
        ae::PF_OutFlag_CUSTOM_UI|ae::PF_OutFlag_WIDE_TIME_INPUT|ae::PF_OutFlag_I_USE_AUDIO,
        ae::PF_OutFlag2_CUSTOM_UI_ASYNC_MANAGER|ae::PF_OutFlag2_I_USE_3D_CAMERA);
}
