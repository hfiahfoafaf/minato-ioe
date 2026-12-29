/// Reads UTF-8 plain text from the OS clipboard (X11, Wayland, or Windows).
/// Falls back to standard Linux clipboard CLI utilities (`wl-paste`, `xclip`, `xsel`)
/// if native `arboard` access fails or returns empty under desktop session quirks.
pub fn read_clipboard_text() -> Option<String> {
    if let Ok(mut cb) = arboard::Clipboard::new()
        && let Ok(txt) = cb.get_text()
        && !txt.is_empty()
    {
        return Some(txt);
    }

    #[cfg(target_os = "linux")]
    {
        read_linux_cli_clipboard()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Cleans a pasted API key by stripping surrounding quotes, spaces, and accidental line breaks.
pub fn sanitize_pasted_api_key(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim_matches('`');
    trimmed
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect()
}

#[cfg(target_os = "linux")]
fn read_linux_cli_clipboard() -> Option<String> {
    use std::process::Command;

    let mut commands: Vec<(&str, &[&str])> = Vec::new();
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        commands.push(("wl-paste", &["--no-newline"]));
    }
    commands.push(("xclip", &["-o", "-selection", "clipboard"]));
    commands.push(("xsel", &["--clipboard", "--output"]));
    commands.push(("xclip", &["-o", "-selection", "primary"]));

    for (bin, args) in commands {
        if let Ok(out) = Command::new(bin).args(args).output()
            && out.status.success()
            && let Ok(txt) = String::from_utf8(out.stdout)
            && !txt.is_empty()
        {
            return Some(txt);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_wrapped_and_quoted_api_keys() {
        assert_eq!(
            sanitize_pasted_api_key("  \"AQ.test_key\r\n_part2\" \n"),
            "AQ.test_key_part2"
        );
        assert_eq!(sanitize_pasted_api_key("`AIzaSy12345`"), "AIzaSy12345");
        assert_eq!(sanitize_pasted_api_key("   \n\t "), "");
    }
}
