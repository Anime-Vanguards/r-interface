use std::path::Path;

/// Replaces what identifies the person or machine in a text: the project folder (as `<project>`), the report's
/// temporary folder, the state folder, the home folder (`~`), and the user and computer names
pub struct Redactor {
    pairs: Vec<(String, String)>,
}

impl Redactor {
    pub fn new(project: &Path, scratch: &Path, state: &Path) -> Redactor {
        let mut pairs: Vec<(String, String)> = Vec::new();
        let mut add = |from: &Path, to: &str| {
            let text = from.to_string_lossy().trim_start_matches(r"\\?\").trim_end_matches(['\\', '/']).to_string();
            if text.len() > 3 {
                pairs.push((text.clone(), to.into()));
                pairs.push((text.replace('\\', "/"), to.into()));
                pairs.push((text.replace('\\', "\\\\"), to.into()));
            }
        };
        add(scratch, "<report>");
        add(state, "<r-interface state>");
        add(project, "<project>");
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            add(Path::new(&home), "~");
        }
        for (variable, to) in [("USERNAME", "<user>"), ("USER", "<user>"), ("COMPUTERNAME", "<computer>"), ("HOSTNAME", "<computer>")] {
            if let Some(value) = std::env::var(variable).ok().filter(|value| value.len() >= 3) {
                pairs.push((value, to.into()));
            }
        }
        // The longest first, so a folder is replaced before the home folder it is in
        pairs.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        let key = crate::download::configured_api_key().and_then(Result::ok);
        Redactor { pairs }.hide_key(key.as_ref().map(crate::download::ApiKey::secret))
    }

    /// Also replaces the Open Cloud API key (as `<api key>`), before anything else, should it ever reach a message
    fn hide_key(mut self, key: Option<&str>) -> Redactor {
        if let Some(key) = key.filter(|key| key.len() >= 8) {
            self.pairs.insert(0, (key.to_string(), "<api key>".into()));
        }
        self
    }

    pub fn apply(&self, text: &str) -> String {
        let mut text = text.to_string();
        for (from, to) in &self.pairs {
            text = replace_ignoring_case(&text, from, to);
        }
        redact_tokens(&text)
    }
}

fn replace_ignoring_case(text: &str, from: &str, to: &str) -> String {
    let lower = text.to_lowercase();
    let needle = from.to_lowercase();
    // (lower-casing keeps byte offsets only for ASCII; other texts are replaced as they are)
    if lower.len() != text.len() || needle.len() != from.len() {
        return text.replace(from, to);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = lower[at..].find(&needle) {
        out.push_str(&text[at..at + found]);
        out.push_str(to);
        at += found + needle.len();
    }
    out.push_str(&text[at..]);
    out
}

/// A run of 200 or more hex digits, as a Roblox cookie's token is, should one ever reach a message (hashes r-interface prints
/// are 64 digits)
fn redact_tokens(text: &str) -> String {
    const LONGEST_KEPT: usize = 199;
    let mut out = String::with_capacity(text.len());
    let mut run = String::new();
    for c in text.chars() {
        if c.is_ascii_hexdigit() {
            run.push(c);
            continue;
        }
        out.push_str(if run.len() > LONGEST_KEPT { "<token>" } else { &run });
        run.clear();
        out.push(c);
    }
    out.push_str(if run.len() > LONGEST_KEPT { "<token>" } else { &run });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redaction_replaces_folders_and_names_case_blind() {
        let redact = Redactor {
            pairs: vec![
                (r"D:\Profiles\Someone\work\game".into(), "<project>".into()),
                ("D:/Profiles/Someone/work/game".into(), "<project>".into()),
                (r"D:\Profiles\Someone".into(), "~".into()),
                ("Someone".into(), "<user>".into()),
            ],
        };
        assert_eq!(redact.apply(r"d:\profiles\someone\work\game\src\A.luau and D:\Profiles\Someone\.rokit"), r"<project>\src\A.luau and ~\.rokit");
        assert_eq!(redact.apply("D:/Profiles/Someone/work/game/x by someone"), "<project>/x by <user>");
        let token = "A1".repeat(150);
        let digest = "f".repeat(64);
        assert_eq!(redact.apply(&format!("value {token} end {digest}")), format!("value <token> end {digest}"));
        // The Open Cloud API key, first: even inside a folder name it never shows
        let redact = redact.hide_key(Some("dummy-report-key/Someone+1="));
        assert_eq!(redact.apply(r"key dummy-report-key/Someone+1= in D:\Profiles\Someone\dummy-report-key/Someone+1="), r"key <api key> in ~\<api key>");
        assert_eq!(Redactor { pairs: Vec::new() }.hide_key(Some("short")).pairs, Vec::<(String, String)>::new(), "not a key");
    }
}
