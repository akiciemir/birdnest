use std::path::Path;
use std::{fs, io};

use tempfile::tempdir;

use super::password::argon_error;
use super::*;

const FAST: KdfParams = KdfParams {
    m_kib: 64,
    t: 1,
    p: 1,
};

const ONE: &str = "first password 1";
const TWO: &str = "second password 2";
const BURN: &str = "burn it all down";

fn account(file: &KeyFile, password: &str) -> Option<(u8, Key)> {
    match file.open(password).unwrap()? {
        Opened::Account { index, key } => Some((index, key)),
        Opened::Wipe => None,
    }
}

fn touch(dir: &Path, names: &[&str]) {
    for name in names {
        fs::write(dir.join(name), b"data").unwrap();
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn opens_the_right_slot() {
    let dir = tempdir().unwrap();
    assert!(KeyFile::load(dir.path()).unwrap().is_none());
    let mut file = KeyFile::new(FAST).unwrap();
    let first = file.set_account(0, ONE).unwrap();
    let second = file.set_account(3, TWO).unwrap();
    file.set_wipe(BURN).unwrap();
    file.save(dir.path()).unwrap();
    file.save(dir.path()).unwrap();
    assert_eq!(names(dir.path()), ["keys.bin"]);

    let file = KeyFile::load(dir.path()).unwrap().unwrap();
    assert!(account(&file, ONE) == Some((0, first)));
    assert!(account(&file, TWO) == Some((3, second)));
    assert!(matches!(file.open(BURN), Ok(Some(Opened::Wipe))));
    assert!(file.open("not a password").unwrap().is_none());
}

#[test]
fn change_keeps_the_key() {
    let mut file = KeyFile::new(FAST).unwrap();
    let key = file.set_account(1, ONE).unwrap();
    file.change_account(1, &key, TWO).unwrap();
    assert!(file.open(ONE).unwrap().is_none());
    assert!(account(&file, TWO) == Some((1, key)));
}

#[test]
fn rejects_bad_passwords() {
    let mut file = KeyFile::new(FAST).unwrap();
    assert!(matches!(
        file.set_account(0, "elevenchars"),
        Err(KeyError::TooShort)
    ));
    // Twelve code points as typed, eleven once composed.
    assert!(matches!(
        file.set_wipe("s\u{327}ifre-kisa1"),
        Err(KeyError::TooShort)
    ));
    let key = file.set_account(0, ONE).unwrap();
    file.set_wipe(BURN).unwrap();
    assert!(matches!(file.set_account(1, ONE), Err(KeyError::Taken)));
    assert!(matches!(file.set_account(0, ONE), Err(KeyError::Taken)));
    assert!(matches!(file.set_account(1, BURN), Err(KeyError::Taken)));
    assert!(matches!(file.set_wipe(ONE), Err(KeyError::Taken)));
    assert!(matches!(file.set_wipe(BURN), Err(KeyError::Taken)));
    assert!(matches!(
        file.change_account(0, &key, BURN),
        Err(KeyError::Taken)
    ));
    assert!(matches!(
        file.change_account(0, &key, ONE),
        Err(KeyError::Taken)
    ));
    assert!(account(&file, ONE) == Some((0, key)));
}

#[test]
#[should_panic(expected = "account index")]
fn account_index_is_checked() {
    let _ = KeyFile::new(FAST).unwrap().set_account(4, ONE);
}

#[test]
fn swapped_slots_do_not_open() {
    let dir = tempdir().unwrap();
    let mut file = KeyFile::new(FAST).unwrap();
    file.set_account(0, ONE).unwrap();
    file.save(dir.path()).unwrap();
    let path = dir.path().join("keys.bin");
    let mut bytes = fs::read(&path).unwrap();
    // Move slot 0 into the wipe position.
    let size = (bytes.len() - 33) / 5;
    bytes.copy_within(33..33 + size, 33 + 4 * size);
    bytes[33..33 + size].fill(0);
    fs::write(&path, bytes).unwrap();
    let file = KeyFile::load(dir.path()).unwrap().unwrap();
    assert!(file.open(ONE).unwrap().is_none());
}

#[test]
fn similar_passwords() {
    assert!(too_similar("correct horse", "CORRECT HORSE"));
    assert!(too_similar("correct horse", "correct hors"));
    assert!(too_similar("correct horse", "Kcorrect horsex"));
    assert!(!too_similar("correct horse", "correct horsexyz"));
    assert!(!too_similar("correct horse", "cXrrXct hXrse"));
    assert!(too_similar("\u{15f}ifre", "s\u{327}ifre"));
    assert!(too_similar(
        "KAPI SIRRI ILIK",
        "kap\u{131} s\u{131}rr\u{131} \u{131}l\u{131}k"
    ));
    assert!(too_similar(
        "\u{130}\u{130}\u{130} B\u{130}R \u{130}K\u{130}",
        "iii bir iki"
    ));
    assert!(too_similar(
        "i\u{307}i\u{307}i\u{307} dot dot",
        "III DOT DOT"
    ));
}

#[test]
fn turkish_letters_match() {
    let one = "\u{15f}ifre-\u{e7}ok-gizli";
    let two = "s\u{327}ifre-c\u{327}ok-gizli";
    let mut file = KeyFile::new(FAST).unwrap();
    let key = file.set_account(2, one).unwrap();
    assert!(account(&file, two) == Some((2, key)));
    let words = new_words().unwrap();
    assert_eq!(
        identity(&words, one).unwrap().public(),
        identity(&words, two).unwrap().public()
    );
}

#[test]
fn damaged_file_is_not_a_wipe() {
    let dir = tempdir().unwrap();
    let mut file = KeyFile::new(FAST).unwrap();
    file.set_account(0, ONE).unwrap();
    file.save(dir.path()).unwrap();
    touch(dir.path(), &["1.db", "settings.json"]);
    let path = dir.path().join("keys.bin");
    let good = fs::read(&path).unwrap();

    let broken = |at: usize, value: u8| {
        let mut bytes = good.clone();
        bytes[at] = value;
        bytes
    };
    // magic, version, huge m, zero t
    for bytes in [
        broken(0, b'X'),
        broken(4, 2),
        broken(8, 0xff),
        broken(9, 0),
        good[..good.len() - 1].to_vec(),
        Vec::new(),
    ] {
        fs::write(&path, &bytes).unwrap();
        assert!(matches!(KeyFile::load(dir.path()), Err(KeyError::Damaged)));
        assert!(!finish_wipe(dir.path()).unwrap());
        assert_eq!(names(dir.path()), ["1.db", "keys.bin", "settings.json"]);
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn wipe_leaves_nothing() {
    let root = tempdir().unwrap();
    let dir = root.path().join("nest");
    let mut file = KeyFile::new(FAST).unwrap();
    file.set_account(0, ONE).unwrap();
    file.save(&dir).unwrap();
    touch(&dir, &["1.db", "settings.json"]);
    fs::create_dir_all(dir.join(TOR_FOLDER).join("keys")).unwrap();
    touch(&dir.join(TOR_FOLDER), &["state", "keys/x"]);
    wipe(&dir).unwrap();
    assert!(!dir.exists());
    wipe(&dir).unwrap();
}

#[test]
fn wipe_spares_foreign_files() {
    let dir = tempdir().unwrap();
    let mut ours = vec![
        "keys.bin".to_string(),
        "keys.wipe".into(),
        "keys.tmp".into(),
        "settings.json".into(),
    ];
    for n in 1..=4 {
        for end in ["", "-journal", "-wal", "-shm"] {
            ours.push(format!("{n}.db{end}"));
        }
    }
    for name in &ours {
        touch(dir.path(), &[name]);
    }
    touch(dir.path(), &["photo.jpg", "5.db"]);
    wipe(dir.path()).unwrap();
    assert_eq!(names(dir.path()), ["5.db", "photo.jpg"]);
}

#[test]
fn failed_delete_does_not_stop_the_wipe() {
    let dir = tempdir().unwrap();
    touch(dir.path(), &["keys.bin", "2.db", "settings.json"]);
    // A directory in place of a file cannot be removed as one.
    fs::create_dir(dir.path().join("1.db")).unwrap();
    assert!(wipe(dir.path()).is_err());
    assert_eq!(names(dir.path()), ["1.db", "keys.wipe"]);
    assert_ne!(fs::read(dir.path().join("keys.wipe")).unwrap(), b"data");
    fs::remove_dir(dir.path().join("1.db")).unwrap();
    assert!(finish_wipe(dir.path()).unwrap());
    assert!(!dir.path().exists());
}

#[test]
fn interrupted_wipe_finishes() {
    for left in [
        &["keys.wipe"][..],
        &["keys.wipe", "1.db", "settings.json"],
        &["keys.wipe", "keys.bin", "4.db"],
    ] {
        let dir = tempdir().unwrap();
        touch(dir.path(), left);
        assert!(finish_wipe(dir.path()).unwrap(), "{left:?}");
        assert!(!dir.path().exists());
        assert!(!finish_wipe(dir.path()).unwrap());
    }
    for kept in [
        &["1.db"][..],
        &["4.db"],
        &["1.db", "keys.bin"],
        &["settings.json"],
    ] {
        let dir = tempdir().unwrap();
        touch(dir.path(), kept);
        assert!(!finish_wipe(dir.path()).unwrap());
        assert_eq!(names(dir.path()), kept);
    }
}

#[test]
fn missing_key_file_keeps_the_databases() {
    for db in DATABASES {
        let dir = tempdir().unwrap();
        touch(dir.path(), &[db]);
        assert!(!finish_wipe(dir.path()).unwrap());
        assert!(matches!(KeyFile::load(dir.path()), Err(KeyError::Missing)));
        assert_eq!(fs::read(dir.path().join(db)).unwrap(), b"data");
    }
    let dir = tempdir().unwrap();
    touch(dir.path(), &["settings.json"]);
    assert!(KeyFile::load(dir.path()).unwrap().is_none());
    touch(dir.path(), &["1.db", "keys.wipe"]);
    assert!(KeyFile::load(dir.path()).unwrap().is_none());
}

/// A folder with a saved key file and one database.
fn nest() -> tempfile::TempDir {
    let dir = tempdir().unwrap();
    let mut file = KeyFile::new(FAST).unwrap();
    file.set_account(0, ONE).unwrap();
    file.save(dir.path()).unwrap();
    touch(dir.path(), &["1.db"]);
    dir
}

#[cfg(windows)]
fn hold(path: &Path, share: u32) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .share_mode(share)
        .open(path)
        .unwrap()
}

// Share flags: 1 read, 2 write, 4 delete.
#[cfg(windows)]
#[test]
fn key_file_that_cannot_be_renamed_is_overwritten() {
    let dir = nest();
    let path = dir.path().join("keys.bin");
    let before = fs::read(&path).unwrap();
    let held = hold(&path, 1 | 2);
    assert!(wipe(dir.path()).is_err());
    assert_eq!(names(dir.path()), ["keys.bin", "keys.wipe"]);
    let after = fs::read(&path).unwrap();
    assert_eq!(after.len(), before.len());
    assert!(
        after[33..]
            .chunks(72)
            .zip(before[33..].chunks(72))
            .all(|(a, b)| a != b)
    );
    assert!(!matches!(
        KeyFile::load(dir.path()).map(|f| f.map(|f| f.open(ONE))),
        Ok(Some(Ok(Some(_))))
    ));
    drop(held);
    assert!(finish_wipe(dir.path()).unwrap());
    assert!(!dir.path().exists());
}

#[test]
fn read_only_key_file_is_overwritten() {
    let dir = nest();
    let outside = tempdir().unwrap();
    let path = dir.path().join("keys.bin");
    // A second name for the same file shows what happened to its bytes.
    let link = outside.path().join("link");
    fs::hard_link(&path, &link).unwrap();
    let before = fs::read(&path).unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();
    wipe(dir.path()).unwrap();
    assert!(!dir.path().exists());
    assert_ne!(fs::read(&link).unwrap(), before);
}

#[cfg(windows)]
#[test]
fn key_file_that_cannot_be_overwritten_is_deleted() {
    for blocked in [false, true] {
        let dir = nest();
        if blocked {
            // A directory in place of a database cannot be removed as a file.
            fs::create_dir(dir.path().join("2.db")).unwrap();
        }
        let held = hold(&dir.path().join("keys.bin"), 1 | 4);
        assert!(wipe(dir.path()).is_err());
        drop(held);
        if blocked {
            assert_eq!(names(dir.path()), ["2.db", "keys.wipe"]);
            assert!(fs::read(dir.path().join("keys.wipe")).unwrap().is_empty());
        } else {
            assert!(!dir.path().exists());
        }
    }
}

#[test]
fn out_of_memory_is_not_damage() {
    assert!(matches!(
        argon_error(argon2::Error::OutOfMemory),
        KeyError::Io(e) if e.kind() == io::ErrorKind::OutOfMemory
    ));
    assert!(matches!(
        argon_error(argon2::Error::SaltTooShort),
        KeyError::Damaged
    ));
}

#[test]
fn identity_is_pinned() {
    // Test-only words and password. A change here breaks every recovery sheet.
    let words = format!("{}art", "abandon ".repeat(23));
    let id = identity(&words, "test password only").unwrap().public();
    let hex: String = id.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        hex,
        "cdc803b5f2492d485ba3d7a58059c7e85af69398821f3d6b0fe1f477962b6a40"
    );
}

#[test]
fn seal_round_trip() {
    let key = derive(ONE, &[7; 16], FAST).unwrap();
    let mut sealed = seal(&key, b"hello").unwrap();
    assert_eq!(unseal(&key, &sealed).unwrap().as_slice(), b"hello");
    assert_ne!(sealed, seal(&key, b"hello").unwrap());
    *sealed.last_mut().unwrap() ^= 1;
    assert!(unseal(&key, &sealed).is_none());
    assert!(unseal(&key, &[0; 5]).is_none());
}

#[test]
fn recovery_is_repeatable() {
    let words = new_words().unwrap();
    assert_eq!(words.split(' ').count(), 24);
    let id = identity(&words, ONE).unwrap().public();
    let shouted = format!("  {}  ", words.to_uppercase().replace(' ', "\n"));
    assert_eq!(identity(&shouted, ONE).unwrap().public(), id);
    assert_ne!(identity(&words, TWO).unwrap().public(), id);
    assert!(matches!(identity(&words, "short"), Err(KeyError::TooShort)));
    let broken = words.replacen(' ', " qqqq ", 1);
    assert!(matches!(identity(&broken, ONE), Err(KeyError::BadWords)));
    // Valid BIP39, but not 24 words.
    let twelve = format!("{}about", "abandon ".repeat(11));
    assert!(matches!(identity(&twelve, ONE), Err(KeyError::BadWords)));
}

#[test]
fn check_number_is_short() {
    let id = iroh::SecretKey::from_bytes(&[1; 32]).public();
    let head = u32::from_be_bytes(id.as_bytes()[..4].try_into().unwrap());
    assert_eq!(u32::from(check_number(&id)), head % 10_000);
}
