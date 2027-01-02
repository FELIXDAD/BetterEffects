//! Original BAE artwork. The built-in preset goes through the same bounded
//! decoder as a package; the app never needs to open a resource directory.
macro_rules! icons {
    ($($name:ident),* $(,)?) => {
        pub(super) fn read(path: &str, _max: usize) -> Result<Vec<u8>, String> {
            match path {
                $(concat!("icons/", stringify!($name), ".svg") => Ok(include_bytes!(
                    concat!("../../../../assets/skins/icons/", stringify!($name), ".svg")
                ).to_vec()),)*
                _ => Err(format!("unknown built-in icon {path}")),
            }
        }
    };
}

icons! {
    Selection,
    Hand,
    Zoom,
    Rotate,
    PanBehind,
    Rectangle,
    Ellipse,
    Pen,
    Type,
    Brush,
    Eraser,
    CloneStamp,
    Orbit,
    Folder,
    Composition,
    Video,
    Picture,
    Eye,
    Lock,
    Unlock,
    Speaker,
    Solo,
    Keyframe,
    KeyframeOutline,
    Stopwatch,
    Search,
    Close,
    Menu,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    Play,
    Pause,
    Stop,
    FirstFrame,
    LastFrame,
    PrevFrame,
    NextFrame,
    Trash,
    Add,
}
