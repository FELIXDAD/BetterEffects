//! Remove local directory names from the exported copy only.
use std::io::{self, BufRead, Write};

/// Read a line at a time, including the last unterminated line. A plug-in
/// can write invalid UTF-8, so keep the rest of the diagnostic usable.
pub(super) fn copy(mut input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    let mut line = Vec::new();
    while input.read_until(b'\n', &mut line)? != 0 {
        let text = String::from_utf8_lossy(&line);
        let mut rest = &*text;
        while let Some((at, prefix)) = path_start(rest) {
            out.write_all(&rest.as_bytes()[..at])?;
            let path = &rest[at + prefix..];
            let end = path_end(path, rest[..at].ends_with(['"', '“']));
            let raw = &path[..end];
            let trimmed = raw.trim_end();
            let local = trimmed.trim_start_matches(['?', '/', '\\']);
            let local = if local.as_bytes().get(1) == Some(&b':') {
                &local[2..]
            } else {
                local
            };
            let mut parts = local.split(['/', '\\']).filter(|s| !s.is_empty());
            let top = parts.next();
            if top.is_some_and(|p| p.eq_ignore_ascii_case("users") || p == "home") {
                out.write_all(b"~")?;
                // Drop the account name even if it contains spaces.
                if parts.next().is_some() {
                    for part in parts {
                        write!(out, "/{part}")?;
                    }
                }
            } else if trimmed.ends_with(['/', '\\']) || top.is_none() {
                out.write_all(b"~")?;
            } else {
                out.write_all(trimmed.rsplit(['/', '\\']).next().unwrap_or("").as_bytes())?;
            }
            out.write_all(&raw.as_bytes()[trimmed.len()..])?;
            rest = &path[end..];
        }
        out.write_all(rest.as_bytes())?;
        line.clear();
    }
    Ok(())
}

fn path_start(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    for (i, &v) in bytes.iter().enumerate() {
        let tail = &bytes[i..];
        if (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) && starts_drive(tail) {
            return Some((i, 3));
        }
        if v == b'\\' && tail.starts_with(b"\\\\") {
            return Some((i, 2));
        }
        if v == b'/'
            && (tail.starts_with(b"/Users/")
                || tail.starts_with(b"/home/")
                || i == 0
                || b" \t=:\"'([<".contains(&bytes[i - 1]))
        {
            if tail.starts_with(b"//") && i > 0 && bytes[i - 1] == b':' {
                if bytes[..i].ends_with(b"file:") {
                    return Some((i - 5, 7));
                }
                continue;
            }
            return Some((i, 1));
        }
    }
    None
}

fn path_end(path: &str, quoted: bool) -> usize {
    for (i, c) in path.char_indices() {
        if matches!(c, '\'' | ',' | ';' | ')' | ']' | '，' | '。') {
            let suffix = &path[i + c.len_utf8()..];
            // Punctuation can be part of a quoted account or directory name.
            // A second drive path still needs its own redaction, even with no space.
            if starts_drive(suffix.as_bytes()) {
                return i;
            }
            if quoted || (!suffix.is_empty() && !suffix.starts_with(char::is_whitespace)) {
                continue;
            }
        }
        if c.is_control()
            || matches!(
                c,
                '"' | '\''
                    | '<'
                    | '>'
                    | '|'
                    | ','
                    | ';'
                    | ':'
                    | ']'
                    | ')'
                    | '，'
                    | '。'
                    | '：'
                    | '”'
            )
        {
            // A drive letter in a file URI or an extended Windows path.
            if c == ':'
                && path[..i].trim_start_matches(['?', '/', '\\']).len() == 1
                && path[i + 1..].starts_with(['/', '\\'])
            {
                continue;
            }
            return i;
        }
        let after = &path.as_bytes()[i + 1..];
        if c == ' '
            && (after.starts_with(b"/") || after.starts_with(b"\\\\") || starts_drive(after))
        {
            return i;
        }
    }
    path.len()
}

fn starts_drive(bytes: &[u8]) -> bool {
    matches!(bytes, [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_non_paths_and_hides_accounts_in_file_uris() {
        let mut out = Vec::new();
        let input = "https://example.org/help 30/1\nfile:///C:/Users/O'Neil/film.mov\n路径：/Users/张三/素材/文件.mov";
        copy(input.as_bytes(), &mut out).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "https://example.org/help 30/1\n~/film.mov\n路径：~/素材/文件.mov"
        );
    }

    #[test]
    fn paths_with_spaces_and_escaped_separators() {
        let mut out = Vec::new();
        let input = concat!(
            r#"open "C:\Users\RUNNER User\Desktop\shot 1.aep" /Users/test/素材/片段.mov"#,
            "\n",
            r#"source="D:\\Private folder\\render 1.exr" -> E:/Secret/final.png"#,
            "\n",
            r#"\\server\share\folder\file.log; /home/editor/projects/test.aep"#,
            "\n",
            "file:///Users/test/Documents/test.aep"
        );
        copy(input.as_bytes(), &mut out).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            concat!(
                "open \"~/Desktop/shot 1.aep\" ~/素材/片段.mov\n",
                "source=\"render 1.exr\" -> final.png\n",
                "file.log; ~/projects/test.aep\n",
                "~/Documents/test.aep"
            )
        );
    }

    #[test]
    fn punctuation_in_quoted_names_and_adjacent_drives() {
        let mut out = Vec::new();
        let input = r#""C:\Users\RUNNER, Test\file.mov" "D:\Films, Work\clip.mov";E:\Jobs\out.exr"#;
        copy(input.as_bytes(), &mut out).unwrap();
        assert_eq!(out, br#""~/file.mov" "clip.mov";out.exr"#);
        out.clear();
        copy(r"D:\Films\clip.mov;E:\Jobs\out.exr".as_bytes(), &mut out).unwrap();
        assert_eq!(out, b"clip.mov;out.exr");
    }
}
