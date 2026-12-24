//! Every string the window asks for is there in German and in English.

use std::collections::BTreeSet;
use std::path::Path;

const LANGUAGES: [&str; 2] = ["en", "de"];

fn manifest(path: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// The keys of all `t!("key")` calls below `folder`.
fn used_keys(folder: &Path, keys: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).expect("the sources") {
        let path = entry.expect("the sources").path();
        if path.is_dir() {
            used_keys(&path, keys);
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("a source file");
        for (at, _) in source.match_indices("t!(") {
            // Not the end of another macro's name, such as `assert!`.
            let before = source[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let argument = source[at + 3..].trim_start();
            if let Some(key) = argument.strip_prefix('"') {
                keys.insert(key[..key.find('"').expect("the end of the key")].to_owned());
            }
        }
    }
}

/// The names of the `%{…}` places of a string.
fn places(text: &str) -> BTreeSet<&str> {
    text.split("%{")
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
        .collect()
}

#[test]
fn no_string_is_missing_in_german_or_english() {
    let locales = rust_i18n_support::load_locales(
        manifest("locales").to_str().expect("a readable path"),
        |_| false,
    );
    let mut keys = BTreeSet::new();
    used_keys(&manifest("src"), &mut keys);
    for language in LANGUAGES {
        keys.extend(
            locales
                .get(language)
                .expect("both languages")
                .keys()
                .cloned(),
        );
    }
    assert!(keys.len() > 50, "the strings were not found");

    let mut wrong = Vec::new();
    for key in &keys {
        let [en, de] = LANGUAGES.map(|language| locales[language].get(key));
        match (en, de) {
            (Some(en), Some(de)) if !en.trim().is_empty() && !de.trim().is_empty() => {
                if places(en) != places(de) {
                    wrong.push(format!("{key}: different places"));
                }
            }
            _ => wrong.push(format!("{key}: missing")),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
