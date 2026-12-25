use std::path::Path;

use iroh::SecretKey;

use crate::i18n::Texts;
use crate::keys::hello::{self, Guard, GuardError, Hello, HelloError};
use crate::keys::{KdfParams, Key, KeyError, KeyFile, Opened};
use crate::store::{Account, Mode, Profile, free_index};
use crate::ui::form::Secret;

pub(crate) struct NewAccount {
    pub(super) profile: Profile,
    pub(super) secret: SecretKey,
    pub(super) main: Secret,
    pub(super) wipe: Secret,
}

impl NewAccount {
    /// The first account. The key file comes first: databases without one are never
    /// touched again, while a key file without databases is a setup to start over.
    pub(crate) fn create(
        self,
        dir: &Path,
        params: KdfParams,
        hello: &dyn Hello,
        t: &'static Texts,
    ) -> Result<Account, &'static str> {
        let slot = || {
            let mut keys = KeyFile::new(params)?;
            let key = keys.set_account(0, &self.main)?;
            keys.set_wipe(&self.wipe)?;
            keys.save(dir)?;
            Ok::<_, KeyError>(key)
        };
        let key = slot().map_err(|_| t.not_created)?;
        self.database(dir, 0, key, params, hello, t)
    }

    /// One more account beside those in the folder. The error says what to do.
    pub(crate) fn add(
        self,
        dir: &Path,
        params: KdfParams,
        hello: &dyn Hello,
        t: &'static Texts,
    ) -> Result<(), &'static str> {
        let index = free_index(dir).ok_or(t.accounts_full)?;
        let Ok(Some(mut keys)) = KeyFile::load(dir) else {
            return Err(t.not_created);
        };
        let key = match keys.open(&self.main).map_err(|_| t.not_checked)? {
            // Left by an attempt that got no further.
            Some(Opened::Account { index: used, key }) if used == index => key,
            Some(_) => return Err(t.password_taken),
            None => {
                let key = keys.set_account(index, &self.main);
                let key = key.map_err(|_| t.not_checked)?;
                keys.save(dir).map_err(|_| t.not_created)?;
                key
            }
        };
        self.database(dir, index, key, params, hello, t).map(drop)
    }

    /// Of a slot that is there. A Secret account is bound to Windows Hello first.
    fn database(
        self,
        dir: &Path,
        index: u8,
        slot_key: Key,
        params: KdfParams,
        hello: &dyn Hello,
        t: &'static Texts,
    ) -> Result<Account, &'static str> {
        let mode = self.profile.mode;
        let create = |key: &Key| {
            Account::create(dir, index, key, &self.secret, self.profile, params)
                .map_err(|_| t.not_created)
        };
        if mode != Mode::Secret {
            hello::remove(dir, index).map_err(|_| t.not_created)?;
            return create(&slot_key);
        }
        let (guard, key) = Guard::new(hello, &slot_key, &self.secret).map_err(|e| why(e, t))?;
        let saved = guard.save(dir, index).map_err(|_| t.not_created);
        let account = saved.and_then(|()| create(&key));
        if account.is_err() {
            let _ = hello::remove(dir, index);
            guard.forget(hello);
        }
        account
    }
}

fn why(error: GuardError, t: &'static Texts) -> &'static str {
    match error {
        GuardError::Hello(HelloError::Refused) => t.secret.refused,
        GuardError::Hello(_) => t.secret.unavailable,
        GuardError::Unsteady => t.secret.unsteady,
        GuardError::Key(_) => t.not_created,
    }
}
