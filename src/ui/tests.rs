use std::time::Duration;

use tempfile::tempdir;
use zeroize::Zeroizing;

use super::*;
use crate::store::{Account, Mode, Profile};

struct NoHello;

impl Hello for NoHello {
    fn is_ready(&self) -> bool {
        false
    }

    fn create(&self, _: &str) -> Result<(), HelloError> {
        Err(HelloError::Unavailable)
    }

    fn sign(&self, _: &str, _: &[u8]) -> Result<Zeroizing<Vec<u8>>, HelloError> {
        Err(HelloError::Unavailable)
    }

    fn forget(&self, _: &str) {}
}

const FAST: KdfParams = KdfParams {
    m_kib: 64,
    t: 1,
    p: 1,
};

/// The tray can lock at any moment, also while the password is still being checked.
#[test]
fn locking_beats_a_login_that_is_still_running() {
    let parent = tempdir().unwrap();
    let dir = parent.path().to_owned();
    let ctx = Context::default();
    let net = NetOptions {
        lan: false,
        mdns: false,
        ..NetOptions::default()
    };
    let mut app = App::new(dir.clone(), FAST, net, Arc::new(NoHello));
    let finish = |app: &mut App| {
        while app.is_working() {
            thread::sleep(Duration::from_millis(5));
            app.finish_work(&ctx);
        }
    };

    app.stage = Stage::Locked(Login::default());
    app.start(&ctx, || {
        Outcome::NoHello(0, Key::default(), HelloError::Refused)
    });
    app.lock(&ctx);
    finish(&mut app);
    assert!(matches!(&app.stage, Stage::Locked(login) if !login.is_secret()));

    let mut keys = crate::keys::KeyFile::new(FAST).unwrap();
    let key = keys.set_account(0, "a main password").unwrap();
    keys.save(&dir).unwrap();
    let profile = Profile {
        name: "Ayşe".into(),
        mode: Mode::Normal,
    };
    let secret = SecretKey::generate();
    let account = Account::create(&dir, 0, &key, &secret, profile, FAST).unwrap();
    app.stage = Stage::Locked(Login::default());
    let enter = app.enter(&ctx);
    app.start(&ctx, move || Outcome::Go(enter(0, account)));
    app.lock(&ctx);
    finish(&mut app);
    assert_eq!(app.screen(), Screen::Locked);
}
