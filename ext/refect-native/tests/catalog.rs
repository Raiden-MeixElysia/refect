//! The online catalog against a server on this machine.

use refect_native::catalog::{Source, search};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;

const INDEX: &str = r#"{"entries": [
    {"id": "a", "name": "Acme One · AutoEQ", "creator": "AutoEQ", "details": "Measured by Oratory", "path": "profiles/a.json"},
    {"id": "b", "name": "Bravo Two · Somebody", "creator": "Somebody", "details": "By ear", "path": "profiles/b.json"}
]}"#;
const PROFILE: &str = r#"{"name": "Other", "preamp": -2.5, "bands": [{"freq": 105, "gain": 4.5, "q": 0.7, "kind": "LowShelf"}]}"#;

/// Answers each request with the next of `replies`, then closes its port.
fn serve(replies: Vec<(u16, &'static str)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for (code, body) in replies {
            let (mut client, _) = listener.accept().unwrap();
            let head = BufReader::new(client.try_clone().unwrap()).lines().map(Result::unwrap);
            head.take_while(|line| !line.is_empty()).for_each(drop);
            write!(client, "HTTP/1.1 {code} Reply\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    base
}

struct Folder(PathBuf);

impl Folder {
    fn new(tag: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("refect-catalog-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    fn source(&self, replies: Vec<(u16, &'static str)>) -> Source {
        Source { base: serve(replies), cache: self.0.join("catalog-index.json") }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn a_downloaded_index_is_searched_and_its_profile_keeps_the_catalog_name() {
    let folder = Folder::new("fresh");
    let source = folder.source(vec![(200, INDEX), (200, PROFILE)]);
    let loaded = source.load().unwrap();
    assert_eq!(loaded.warning, None);
    let (total, shown) = search(&loaded.profiles, "", 1);
    assert_eq!((total, shown.len()), (2, 1));
    let (_, shown) = search(&loaded.profiles, " ORATORY ", 100);
    assert_eq!(shown.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["a"]);
    let preset = source.download(shown[0]).unwrap();
    assert_eq!((preset.name.as_str(), preset.preamp, preset.bands.len()), ("Acme One · AutoEQ", -2.5, 10));
}

#[test]
fn a_failed_or_broken_download_shows_the_kept_index_and_says_so() {
    let folder = Folder::new("kept");
    folder.source(vec![(200, INDEX)]).load().unwrap();
    let twice = r#"{"entries": [{"id": "c", "name": "", "creator": "", "details": "", "path": ""}, {"id": "c", "name": "", "creator": "", "details": "", "path": ""}]}"#;
    let blank = r#"{"entries": [{"id": " ", "name": "", "creator": "", "details": "", "path": ""}]}"#;
    for reply in [(503, ""), (200, r#"{"entries": [{"id": "c"}]}"#), (200, twice), (200, blank)] {
        let loaded = folder.source(vec![reply]).load().unwrap();
        assert_eq!(loaded.profiles.len(), 2);
        let warning = loaded.warning.unwrap();
        assert!(warning.starts_with("Could not refresh preset catalog; showing cached copy: "), "{warning}");
    }
}

#[test]
fn without_a_kept_index_the_error_names_what_failed() {
    let folder = Folder::new("none");
    let failed = |reply| folder.source(vec![reply]).load().unwrap_err();
    assert!(failed((503, "")).starts_with("Could not download preset catalog: "));
    assert!(failed((200, "{}")).starts_with("Invalid preset catalog: "));
}

#[test]
fn a_profile_that_cannot_be_had_or_read_names_itself() {
    let folder = Folder::new("profile");
    let source = folder.source(vec![(200, INDEX), (404, ""), (200, "nonsense")]);
    let profile = source.load().unwrap().profiles.remove(1);
    assert!(source.download(&profile).unwrap_err().starts_with("Could not download preset Bravo Two · Somebody: "));
    assert!(source.download(&profile).unwrap_err().starts_with("Invalid preset Bravo Two · Somebody: "));
}
