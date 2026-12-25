use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use serde_json::Value;

fn sources(dir: &Path, into: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            into.insert(path.to_str().unwrap().replace('\\', "/"));
        }
    }
}

/// A map that is out of date misleads more than none.
#[test]
fn map_knows_every_source_file() {
    let map: Value = serde_json::from_slice(&fs::read("docs/map.json").unwrap()).unwrap();
    let items = map["items"].as_array().unwrap();
    let by_id: HashMap<_, _> = items.iter().map(|item| (&item["id"], item)).collect();
    let mut mapped = BTreeSet::new();
    for item in items {
        let mut path = item["name"].as_str().unwrap().to_owned();
        let mut parent = &item["parentId"];
        while let Some(folder) = by_id.get(parent) {
            path = format!("{}/{path}", folder["name"].as_str().unwrap());
            parent = &folder["parentId"];
        }
        let is_ours = path.starts_with("src/") || path.starts_with("tests/");
        if is_ours && item["type"] == "file" {
            let text = item["description"].as_str().unwrap();
            assert!(
                !text.is_empty(),
                "docs/map.json does not say what {path} does"
            );
            mapped.insert(path);
        }
    }
    let mut found = BTreeSet::new();
    sources(Path::new("src"), &mut found);
    sources(Path::new("tests"), &mut found);
    assert_eq!(
        mapped, found,
        "docs/map.json (left) and the files (right) differ"
    );
}
