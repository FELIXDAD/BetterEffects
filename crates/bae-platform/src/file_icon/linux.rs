//! Shared MIME database and the current Freedesktop icon theme.
use std::{env, fs, path::PathBuf, sync::LazyLock};

static ROOTS: LazyLock<Vec<PathBuf>> = LazyLock::new(|| {
    let mut roots = Vec::new();
    if let Some(data) = directories::BaseDirs::new() {
        roots.push(data.data_dir().to_owned());
    }
    let dirs = env::var_os("XDG_DATA_DIRS")
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    roots.extend(env::split_paths(&dirs).filter(|p| p.is_absolute()));
    roots
});

fn safe(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c))
}

static THEMES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let mut names = Vec::new();
    if let Ok(o) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
    {
        let v = String::from_utf8_lossy(&o.stdout);
        let theme = v.trim().trim_matches('\'');
        if safe(theme) {
            names.push(theme.to_owned())
        }
    }
    for theme in ["hicolor", "Adwaita", "breeze"] {
        if !names.iter().any(|t| t == theme) {
            names.push(theme.to_owned());
        }
    }
    names
});

fn mime(ext: &str) -> Option<String> {
    let pattern = format!("*.{ext}");
    for root in ROOTS.iter() {
        let Ok(globs) = fs::read_to_string(root.join("mime/globs2")) else {
            continue;
        };
        if let Some((_, kind)) = globs
            .lines()
            .filter_map(|line| {
                let mut fields = line.split(':');
                let weight = fields.next()?.parse::<u32>().ok()?;
                let kind = fields.next()?;
                fields
                    .next()?
                    .eq_ignore_ascii_case(&pattern)
                    .then_some((weight, kind))
            })
            .max_by_key(|s| s.0)
        {
            let name = kind.replace('/', "-");
            if safe(&name) && name != "application-octet-stream" {
                return Some(name);
            }
        }
    }
    None
}

pub(super) fn icon(ext: &str, side: usize) -> Option<Vec<u8>> {
    let kind = mime(ext)?;
    let mut sizes = [16usize, 22, 24, 32, 48, 64, 96, 128, 256];
    sizes.sort_by_key(|n| (*n < side, n.abs_diff(side)));
    for theme in THEMES.iter() {
        for n in sizes {
            for root in ROOTS.iter() {
                for dir in [format!("{n}x{n}/mimetypes"), format!("mimetypes/{n}")] {
                    let file = root
                        .join("icons")
                        .join(theme)
                        .join(dir)
                        .join(format!("{kind}.png"));
                    if file
                        .metadata()
                        .is_ok_and(|m| m.is_file() && m.len() < 2_000_000)
                        && let Ok(data) = fs::read(&file)
                        && let Some(bitmap) = super::png(&data, side)
                    {
                        return Some(bitmap);
                    }
                }
            }
        }
    }
    None
}
