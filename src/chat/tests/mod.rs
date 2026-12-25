mod deletion;
mod delivery;
mod locked;
mod secret;

use anyhow::Result;
use iroh::{EndpointId, SecretKey};
use tempfile::{TempDir, tempdir};
use vodozemac::olm::{Account as OlmAccount, OlmMessage, Session, SessionConfig};

use super::*;
use crate::keys::{KdfParams, Key};
use crate::store::{Account, Mode, Profile};

const FAST: KdfParams = KdfParams {
    m_kib: 64,
    t: 1,
    p: 1,
};

const CHAT: &str = "chat password one";

struct Device {
    account: Account,
    id: EndpointId,
    password: Option<&'static str>,
    dir: TempDir,
}

impl Device {
    fn new(mode: Mode) -> Device {
        Device::with_secret(mode, &SecretKey::generate())
    }

    fn with_secret(mode: Mode, secret: &SecretKey) -> Device {
        let dir = tempdir().unwrap();
        let profile = Profile {
            name: "Deniz".into(),
            mode,
        };
        let key = Key::new([1; 32]);
        Device {
            account: Account::create(dir.path(), 0, &key, secret, profile, FAST).unwrap(),
            id: secret.public(),
            password: mode.has_chat_passwords().then_some(CHAT),
            dir,
        }
    }

    fn reopen(&mut self) {
        let key = Key::new([1; 32]);
        self.account = Account::open(self.dir.path(), 0, &key).unwrap().unwrap();
    }

    fn add(&mut self, peer: &Device, session: Session) {
        self.account
            .put_contact(peer.id, "Ali", session, self.password)
            .unwrap();
    }

    fn unlock(&mut self, peer: &Device) -> Result<bool> {
        self.account.unlock_chat(&peer.id, CHAT)
    }

    fn send(&mut self, to: &Device, text: &str) -> MessageId {
        self.account.send(&to.id, text).unwrap()
    }

    fn pending(&self, to: &Device) -> Vec<Frame> {
        self.account.pending(&to.id).unwrap()
    }

    fn receive(&mut self, from: &Device, frame: Frame) -> Option<Frame> {
        self.account.receive(&from.id, frame).unwrap()
    }

    /// Hands over everything that waits. The acknowledgements get lost.
    fn hand_over(&self, to: &mut Device) -> Vec<Frame> {
        let frames = self.pending(to).into_iter();
        frames.filter_map(|f| to.receive(self, f)).collect()
    }

    fn deliver(&mut self, to: &mut Device) {
        for ack in self.hand_over(to) {
            assert_eq!(self.receive(to, ack), None);
        }
    }

    fn messages(&self, with: &Device) -> Vec<(String, State)> {
        let messages = self.account.messages(&with.id).unwrap().into_iter();
        messages.map(|m| (m.text, m.state)).collect()
    }

    fn texts(&self, with: &Device) -> Vec<String> {
        let messages = self.messages(with).into_iter();
        messages.map(|(text, _)| text).collect()
    }

    fn unread(&self) -> u32 {
        self.account.contacts().unwrap()[0].unread
    }

    fn count(&self, table: &str) -> u32 {
        let sql = format!("SELECT count(*) FROM {table}");
        self.account.db.query_row(&sql, [], |r| r.get(0)).unwrap()
    }

    fn read_only(&self, on: bool) {
        let db = &self.account.db;
        db.pragma_update(None, "query_only", on).unwrap();
    }
}

fn sessions() -> (Session, Session) {
    let (a, mut b) = (OlmAccount::new(), OlmAccount::new());
    b.generate_one_time_keys(1);
    let one_time = *b.one_time_keys().values().next().unwrap();
    let config = SessionConfig::version_1();
    let mut outbound = a
        .create_outbound_session(config, b.curve25519_key(), one_time)
        .unwrap();
    let OlmMessage::PreKey(first) = outbound.encrypt("").unwrap() else {
        panic!("a new session starts with a pre-key message");
    };
    let inbound = b
        .create_inbound_session(config, a.curve25519_key(), &first)
        .unwrap();
    (outbound, inbound.session)
}

fn pair(a: &mut Device, b: &mut Device) {
    let (outbound, inbound) = sessions();
    a.add(b, outbound);
    b.add(a, inbound);
}

fn paired(a: Mode, b: Mode) -> (Device, Device) {
    let (mut a, mut b) = (Device::new(a), Device::new(b));
    pair(&mut a, &mut b);
    (a, b)
}

/// A well-formed message that names the given session, which cannot open it.
fn forged(id: MessageId, session: String) -> Frame {
    let plain = pack(1, false, "forged").unwrap();
    match encrypt(&mut sessions().0, id, &plain).unwrap() {
        Frame::Message { kind, body, .. } => Frame::Message {
            id,
            session,
            kind,
            body,
        },
        other => other,
    }
}
