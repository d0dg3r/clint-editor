//! Hearing about new versions: which ones, how often, and what is asked of the network.

mod common;

use editor::Updates;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime};

const HOUR: Duration = Duration::from_secs(60 * 60);

fn release(tag: &str, prerelease: bool) -> String {
    format!(r#"{{"tag_name":"{tag}","name":"Clint","draft":false,"prerelease":{prerelease}}}"#)
}

fn nightly(version: &str) -> String {
    format!(r#"{{"tag_name":"nightly","name":"Clint {version}","draft":false,"prerelease":true}}"#)
}

/// A server that gives every request this answer and passes on what was asked.
fn server(status: &str, body: &str) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/releases", listener.local_addr().unwrap());
    let answer = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let (asked, requests) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            let _ = stream.write_all(answer.as_bytes());
            if asked.send(String::from_utf8(request).unwrap()).is_err() {
                break;
            }
        }
    });
    (address, requests)
}

/// What the user of `running` hears if the list holds these releases.
fn told(test: &str, running: &str, releases: &[String]) -> Option<String> {
    let folder = common::folder(&format!("updates_{test}"));
    let (address, _requests) = server("200 OK", &format!("[{}]", releases.join(",")));
    Updates::new(&folder, running)
        .with_source(&address)
        .look(SystemTime::now())
        .map(|release| release.version())
}

#[test]
fn a_finished_version_hears_only_about_newer_finished_ones() {
    let list = [
        release("v0.10.0-rc.1", true),
        // Marked wrongly.
        release("v0.11.0-rc.1", false),
        release("v0.12.0", true),
        nightly("0.13.0-nightly.20270101"),
        release("v0.9.0", false),
        release("v0.10.0", false),
        r#"{"tag_name":"v2.0.0","draft":true,"prerelease":false}"#.to_owned(),
    ];
    // Numbers are compared, not letters: 10 comes after 9.
    assert_eq!(told("final", "0.9.0", &list).as_deref(), Some("0.10.0"));
    assert_eq!(told("final_same", "0.10.0", &list), None);
    assert_eq!(told("final_older", "1.0.0", &list), None);
}

#[test]
fn a_pre_release_hears_about_newer_pre_releases_and_the_finished_one() {
    let mut list = vec![
        release("v1.0.0-rc.10", true),
        release("v1.0.0-rc.9", true),
        release("v1.0.0-beta.2", true),
        nightly("1.1.0-nightly.20270101"),
    ];
    assert_eq!(
        told("pre", "1.0.0-rc.9", &list).as_deref(),
        Some("1.0.0-rc.10")
    );
    assert_eq!(told("pre_same", "1.0.0-rc.10", &list), None);
    list.push(release("v1.0.0", false));
    assert_eq!(
        told("pre_final", "1.0.0-rc.10", &list).as_deref(),
        Some("1.0.0")
    );
}

#[test]
fn a_nightly_hears_about_later_nightlies_and_higher_numbers() {
    let later = nightly("0.2.0-nightly.20270102");
    // Older than the nightly although its name sorts after it.
    let candidate = release("v0.2.0-rc.1", true);
    let same_numbers = release("v0.2.0", false);
    let list = [candidate.clone(), same_numbers.clone(), later];
    assert_eq!(
        told("nightly", "0.2.0-nightly.20270101", &list).as_deref(),
        Some("0.2.0-nightly.20270102")
    );
    assert_eq!(told("nightly_same", "0.2.0-nightly.20270102", &list), None);
    let list = [candidate, same_numbers, release("v0.3.0", false)];
    assert_eq!(
        told("nightly_final", "0.2.0-nightly.20270102", &list).as_deref(),
        Some("0.3.0")
    );
}

#[test]
fn each_version_has_its_download_page() {
    let page = |test: &str, running: &str, entry: String| {
        let folder = common::folder(&format!("updates_{test}"));
        let (address, _requests) = server("200 OK", &format!("[{entry}]"));
        let updates = Updates::new(&folder, running).with_source(&address);
        updates.look(SystemTime::now()).unwrap().page()
    };
    assert_eq!(
        page("page", "0.1.0", release("v0.2.0", false)),
        "https://github.com/d0dg3r/clint-editor/releases/tag/v0.2.0"
    );
    let entry = nightly("0.2.0-nightly.20270102");
    assert_eq!(
        page("page_nightly", "0.2.0-nightly.20270101", entry),
        "https://github.com/d0dg3r/clint-editor/releases/tag/nightly"
    );
}

#[test]
fn an_unusable_answer_stays_silent() {
    let good = release("v9.0.0", false);
    let long = release(&format!("v9.0.0-{}", "a".repeat(100)), true);
    for (index, (status, body)) in [
        ("200 OK", String::new()),
        (
            "200 OK",
            "<html>Please log in to this network</html>".into(),
        ),
        ("200 OK", r#"{"message":"rate limit"}"#.into()),
        ("200 OK", "[]".into()),
        ("200 OK", format!("[{good}")),
        ("200 OK", format!("[{long}]")),
        ("200 OK", format!("[{}]", release("9.0.0", false))),
        (
            "200 OK",
            format!("[{}]", release("v9.0.0/../../evil", false)),
        ),
        ("403 Forbidden", format!("[{good}]")),
    ]
    .into_iter()
    .enumerate()
    {
        let folder = common::folder(&format!("updates_unusable_{index}"));
        let (address, requests) = server(status, &body);
        let updates = Updates::new(&folder, "0.1.0-rc.1").with_source(&address);
        assert_eq!(updates.look(SystemTime::now()), None, "{status} {body}");
        requests.try_recv().expect("the server was asked");
    }
    // One strange entry does not hide the others.
    let list = [r#"{"tag_name":7}"#.to_owned(), "null".into(), good];
    assert_eq!(told("strange", "0.1.0", &list).as_deref(), Some("9.0.0"));
}

#[test]
fn without_network_it_stays_silent_and_does_not_try_again_at_once() {
    let folder = common::folder("updates_offline");
    let now = SystemTime::now();
    let offline = Updates::new(&folder, "0.1.0").with_source("http://127.0.0.1:1/releases");
    assert_eq!(offline.look(now), None);
    let (address, requests) = server("200 OK", &format!("[{}]", release("v0.2.0", false)));
    let updates = Updates::new(&folder, "0.1.0").with_source(&address);
    assert_eq!(updates.look(now + HOUR), None);
    assert!(requests.try_recv().is_err());
    assert!(updates.look(now + 25 * HOUR).is_some());
}

#[test]
fn it_asks_once_a_day_and_remembers_the_answer() {
    let folder = common::folder("updates_daily");
    let (address, requests) = server("200 OK", &format!("[{}]", release("v0.2.0", false)));
    let updates = Updates::new(&folder, "0.1.0").with_source(&address);
    let now = SystemTime::now();
    assert!(updates.look(now).is_some());
    // The app is started again.
    let again = Updates::new(&folder, "0.1.0").with_source(&address);
    assert_eq!(again.look(now + 23 * HOUR).unwrap().version(), "0.2.0");
    assert_eq!(requests.try_iter().count(), 1);
    // The new version is installed.
    let installed = Updates::new(&folder, "0.2.0").with_source(&address);
    assert_eq!(installed.look(now + 23 * HOUR), None);
    assert!(again.look(now + 25 * HOUR).is_some());
    assert_eq!(requests.try_iter().count(), 1);
}

#[test]
fn the_request_says_nothing_about_the_person_or_the_version() {
    let folder = common::folder("updates_request Familie Müller");
    let (address, requests) = server("200 OK", "[]");
    let updates = Updates::new(&folder, "0.1.77").with_source(&address);
    updates.look(SystemTime::now());
    let request = requests.try_recv().unwrap();
    let mut lines: Vec<&str> = request.trim_end().split("\r\n").collect();
    lines.retain(|line| !line.starts_with("Host: "));
    assert_eq!(
        lines,
        [
            "GET /releases HTTP/1.1",
            "User-Agent: Clint",
            "Accept: application/vnd.github+json"
        ]
    );
}

#[test]
fn switched_off_it_stays_off_and_asks_nothing() {
    let folder = common::folder("updates_off").join("not there yet");
    let (address, requests) = server("200 OK", &format!("[{}]", release("v0.2.0", false)));
    let updates = Updates::new(&folder, "0.1.0").with_source(&address);
    assert!(updates.wanted());
    updates.set_wanted(false);
    let again = Updates::new(&folder, "0.1.0").with_source(&address);
    assert!(!again.wanted());
    assert_eq!(again.look(SystemTime::now()), None);
    assert!(requests.try_recv().is_err());
    again.set_wanted(true);
    assert!(again.look(SystemTime::now()).is_some());
    // What was chosen can no longer be read, so nothing is asked.
    std::fs::write(folder.join("updates.json"), "{").unwrap();
    assert!(!again.wanted());
}

#[test]
fn a_dismissed_version_is_not_shown_again_but_the_next_one_is() {
    let folder = common::folder("updates_dismissed");
    let (address, _requests) = server("200 OK", &format!("[{}]", release("v0.2.0", false)));
    let updates = Updates::new(&folder, "0.1.0").with_source(&address);
    let now = SystemTime::now();
    updates.dismiss(&updates.look(now).unwrap());
    assert_eq!(updates.look(now), None);
    assert_eq!(updates.look(now + 25 * HOUR), None);
    let (address, _requests) = server("200 OK", &format!("[{}]", release("v0.3.0", false)));
    let updates = updates.with_source(&address);
    let next = updates.look(now + 50 * HOUR).unwrap();
    assert_eq!(next.version(), "0.3.0");
}
