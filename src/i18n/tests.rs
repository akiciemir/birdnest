use super::*;
use super::{far, secret, texts};

#[test]
fn languages_match() {
    let pairs = texts::PAIRS.iter().chain(far::PAIRS).chain(secret::PAIRS);
    for (key, en, tr) in pairs {
        assert!(!en.trim().is_empty() && !tr.trim().is_empty(), "{key}");
        for gap in ["{n}", "{name}"] {
            assert_eq!(en.contains(gap), tr.contains(gap), "{key}");
        }
    }
}

#[test]
fn names_are_found_and_sorted_as_people_expect() {
    for (wanted, name) in [
        ("ayse", "Ayşe"),
        ("IŞIK", "Işık"),
        ("can", "Ali Can"),
        ("", "Ece"),
    ] {
        assert!(Lang::Tr.finds(wanted, name), "{wanted}");
    }
    assert!(!Lang::Tr.finds("mert", "Ayşe"));

    let mut names = ["Zeki", "Şule", "çağan", "Cem", "Sami"];
    names.sort_by(|a, b| Lang::Tr.order(a, b));
    assert_eq!(names, ["Cem", "çağan", "Sami", "Şule", "Zeki"]);
}
