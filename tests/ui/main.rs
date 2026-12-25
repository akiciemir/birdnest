mod chats;
#[path = "../common/cloud.rs"]
mod cloud;
mod far;
mod hello;
mod login;
mod screens;
mod secret;
mod settings;
mod setup;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cloud::Cloud;
use eframe::egui::accesskit::Role;
use eframe::egui::{self, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iroh::address_lookup::memory::MemoryLookup;
use iroh::{EndpointId, SecretKey};
use tempfile::{TempDir, tempdir};
use vodozemac::olm::{Account as OlmAccount, OlmMessage, Session, SessionConfig};

use birdnest::chat::State;
use birdnest::i18n::Texts;
use birdnest::keys::{KdfParams, KeyFile, Opened};
use birdnest::net::{Net, NetOptions, Way};
use birdnest::store::{Account, Mode, Profile};
use birdnest::ui::{App, Screen};
use hello::FakeHello;

const FAST: KdfParams = KdfParams {
    m_kib: 64,
    t: 1,
    p: 1,
};

const PATIENCE: Duration = Duration::from_secs(120);
const RECOVERY: &str = "recovery password";
const MAIN: &str = "main password one";
const WIPE: &str = "everything must go";
const CHAT: &str = "chat password one";

struct Window {
    ui: Harness<'static, App>,
    dir: PathBuf,
    /// Where this device finds the others.
    known: MemoryLookup,
    /// What stands in for the Tor network.
    cloud: Cloud,
    hello: Arc<FakeHello>,
    _parent: TempDir,
}

impl Window {
    fn at(parent: TempDir, dir: PathBuf) -> Window {
        Window::under(Cloud::default(), parent, dir)
    }

    fn under(cloud: Cloud, parent: TempDir, dir: PathBuf) -> Window {
        let known = MemoryLookup::new();
        let hello = Arc::new(FakeHello::default());
        Window {
            ui: harness(&dir, &known, &cloud, &hello),
            dir,
            known,
            cloud,
            hello,
            _parent: parent,
        }
    }

    /// The folder does not exist yet.
    fn new() -> Window {
        let parent = tempdir().unwrap();
        let dir = parent.path().join("nest");
        Window::at(parent, dir)
    }

    /// Logged in to an account that was prepared before.
    fn open(mode: Mode, prepare: impl FnOnce(&mut Account)) -> Window {
        Window::open_with(&SecretKey::generate(), mode, prepare)
    }

    fn open_with(secret: &SecretKey, mode: Mode, prepare: impl FnOnce(&mut Account)) -> Window {
        Window::open_under(Cloud::default(), secret, mode, prepare)
    }

    fn open_under(
        cloud: Cloud,
        secret: &SecretKey,
        mode: Mode,
        prepare: impl FnOnce(&mut Account),
    ) -> Window {
        let parent = tempdir().unwrap();
        let dir = parent.path().join("nest");
        let mut keys = KeyFile::new(FAST).unwrap();
        keys.set_wipe(WIPE).unwrap();
        let key = keys.set_account(0, MAIN).unwrap();
        keys.save(&dir).unwrap();
        let name = "Deniz".into();
        let profile = Profile { name, mode };
        prepare(&mut Account::create(&dir, 0, &key, secret, profile, FAST).unwrap());
        let mut window = Window::under(cloud, parent, dir);
        window.log_in(MAIN);
        assert_eq!(window.screen(), Screen::Open);
        window
    }

    /// With accounts from the first slot on.
    fn with_accounts(accounts: &[(&str, &str)]) -> Window {
        let parent = tempdir().unwrap();
        let dir = parent.path().join("nest");
        let mut keys = KeyFile::new(FAST).unwrap();
        keys.set_wipe(WIPE).unwrap();
        for (index, (name, password)) in (0..).zip(accounts) {
            let key = keys.set_account(index, password).unwrap();
            keys.save(&dir).unwrap();
            let profile = Profile {
                name: (*name).into(),
                mode: Mode::Normal,
            };
            let secret = SecretKey::generate();
            Account::create(&dir, index, &key, &secret, profile, FAST).unwrap();
        }
        Window::at(parent, dir)
    }

    fn restart(&mut self) {
        self.ui = harness(&self.dir, &self.known, &self.cloud, &self.hello);
    }

    fn t(&self) -> &'static Texts {
        self.ui.state().texts()
    }

    fn screen(&self) -> Screen {
        self.ui.state().screen()
    }

    fn shows(&self, text: &str) -> bool {
        self.ui.query_by_label(text).is_some()
    }

    fn mentions(&self, text: &str) -> bool {
        self.ui.query_all_by_label_contains(text).next().is_some()
    }

    /// For what the network does.
    fn wait(&mut self, what: &str, done: impl Fn(&Window) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !done(self) {
            assert!(Instant::now() < end, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(5));
            self.ui.run_steps(1);
        }
    }

    /// A row of the list, a message or a menu item.
    fn click_what_mentions(&mut self, text: &str) {
        let button = self.ui.get_all_by_role(Role::Button).find(|node| {
            let label = node.accesskit_node().label();
            label.is_some_and(|label| label.contains(text))
        });
        button.expect(text).click();
        self.settle();
    }

    fn write(&mut self, text: &str) {
        self.ui.event(egui::Event::Text(text.into()));
        self.ui.run_steps(2);
    }

    fn press(&mut self, modifiers: Modifiers, key: Key) {
        self.ui.key_press_modifiers(modifiers, key);
        self.settle();
    }

    /// Until the work in the background is done.
    fn settle(&mut self) {
        let end = Instant::now() + PATIENCE;
        self.ui.run_steps(3);
        while self.ui.state().is_working() {
            assert!(Instant::now() < end, "timed out");
            std::thread::sleep(Duration::from_millis(5));
            self.ui.run_steps(1);
        }
        self.ui.run_steps(3);
    }

    fn click(&mut self, label: &str) {
        self.ui
            .get_by_role_and_label(egui::accesskit::Role::Button, label)
            .click();
        self.settle();
    }

    /// Replaces what is in the field.
    fn fill(&mut self, label: &str, text: &str) {
        let is_field = |node: &egui_kittest::Node<'_>| {
            use egui::accesskit::Role::{MultilineTextInput, PasswordInput, TextInput};
            matches!(
                node.accesskit_node().role(),
                TextInput | PasswordInput | MultilineTextInput
            )
        };
        let field = || {
            let all = self.ui.get_all_by_label(label);
            all.into_iter().find(is_field).expect("no such field")
        };
        field().focus();
        self.ui.run_steps(2);
        self.ui
            .key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        self.ui.run_steps(1);
        self.ui.key_press(Key::Backspace);
        self.ui.run_steps(1);
        if !text.is_empty() {
            self.ui.event(egui::Event::Text(text.into()));
        }
        self.ui.run_steps(2);
    }

    fn log_in(&mut self, password: &str) {
        self.fill(self.t().password, password);
        self.click(self.t().login_open);
    }

    fn new_password(&mut self, password: &str) {
        self.fill(self.t().new_password, password);
        self.fill(self.t().again, password);
    }

    /// Up to the choice of the main password.
    fn set_up_recovery(&mut self) {
        let t = self.t();
        self.fill(t.name_label, "Ayşe");
        self.click(t.next);
        self.click(t.written);
        self.new_password(RECOVERY);
        self.click(t.next);
        assert!(self.shows(t.number_title));
        self.click(t.written);
        assert!(self.shows(t.main_title));
    }

    fn set_up(&mut self) {
        let t = self.t();
        self.set_up_recovery();
        self.new_password(MAIN);
        self.click(t.next);
        self.new_password(WIPE);
        self.click(t.create);
    }
}

/// Stays on this computer, so Windows does not ask about the firewall.
fn network(known: &MemoryLookup, cloud: &Cloud) -> NetOptions {
    NetOptions {
        mdns: false,
        known: Some(known.clone()),
        retry: Duration::from_millis(200),
        far: vec![(Way::Tor, cloud.carrier())],
        ..NetOptions::default()
    }
}

fn harness(
    dir: &Path,
    known: &MemoryLookup,
    cloud: &Cloud,
    hello: &Arc<FakeHello>,
) -> Harness<'static, App> {
    let mut ui = Harness::builder()
        .with_size(vec2(1040.0, 680.0))
        .build_ui_state(
            |ui, app: &mut App| {
                app.tick(ui.ctx());
                app.frame(ui);
            },
            App::new(dir.to_owned(), FAST, network(known, cloud), hello.clone()),
        );
    ui.run_steps(3);
    ui
}

/// The two ends of a conversation.
fn sessions() -> (Session, Session) {
    let (a, mut b) = (OlmAccount::new(), OlmAccount::new());
    b.generate_one_time_keys(1);
    let one_time = *b.one_time_keys().values().next().unwrap();
    let config = SessionConfig::version_1();
    let outbound = a.create_outbound_session(config, b.curve25519_key(), one_time);
    let mut outbound = outbound.unwrap();
    let OlmMessage::PreKey(first) = outbound.encrypt("").unwrap() else {
        panic!("a new session starts with a pre-key message");
    };
    let inbound = b.create_inbound_session(config, a.curve25519_key(), &first);
    (outbound, inbound.unwrap().session)
}

fn stranger() -> EndpointId {
    SecretKey::generate().public()
}

/// Adds a contact who never answers.
fn add(account: &mut Account, name: &str, password: Option<&str>) -> EndpointId {
    let id = stranger();
    let session = sessions().0;
    account.put_contact(id, name, session, password).unwrap();
    id
}

/// Another device without a window.
struct Friend {
    account: Arc<Mutex<Account>>,
    net: Net,
    known: MemoryLookup,
    id: EndpointId,
    _dir: TempDir,
}

impl Friend {
    /// Knows `other` already.
    fn of(other: &SecretKey, session: Session, cloud: &Cloud) -> Friend {
        let dir = tempdir().unwrap();
        let secret = SecretKey::generate();
        let profile = Profile {
            name: "Ayşe".into(),
            mode: Mode::Normal,
        };
        let key = birdnest::keys::Key::new([1; 32]);
        let mut account = Account::create(dir.path(), 0, &key, &secret, profile, FAST).unwrap();
        let id = other.public();
        account.put_contact(id, "Deniz", session, None).unwrap();
        // As if they had been connected before.
        let address = cloud.carrier().address(other).unwrap();
        let reach = [(Way::Tor.number(), address)];
        account.set_reach(&id, &reach).unwrap();
        let account = Arc::new(Mutex::new(account));
        let known = MemoryLookup::new();
        let net = Net::start(account.clone(), network(&known, cloud), channel().0, || {}).unwrap();
        Friend {
            account,
            net,
            known,
            id: secret.public(),
            _dir: dir,
        }
    }

    fn send(&self, to: EndpointId, text: &str) {
        self.account.lock().unwrap().send(&to, text).unwrap();
        self.net.flush(to);
    }

    fn messages(&self, with: EndpointId) -> Vec<(String, State)> {
        let messages = self.account.lock().unwrap().messages(&with).unwrap();
        messages.into_iter().map(|m| (m.text, m.state)).collect()
    }
}

/// A window and a friend who can reach each other.
fn window_with_friend(mode: Mode) -> (Window, Friend, EndpointId) {
    let secret = SecretKey::generate();
    let (ours, theirs) = sessions();
    let cloud = Cloud::default();
    let friend = Friend::of(&secret, theirs, &cloud);
    let password = mode.has_chat_passwords().then_some(CHAT);
    let window = Window::open_under(cloud, &secret, mode, |account| {
        account
            .put_contact(friend.id, "Ayşe", ours, password)
            .unwrap();
    });
    window.known.set_endpoint_info(friend.net.addr().unwrap());
    if let Some(addr) = window.ui.state().addr() {
        friend.known.set_endpoint_info(addr);
    }
    (window, friend, secret.public())
}

/// Until the network has done something with two windows.
fn both(old: &mut Window, new: &mut Window, done: &dyn Fn(&Window, &Window) -> bool) {
    let end = Instant::now() + PATIENCE;
    while !done(old, new) {
        assert!(Instant::now() < end, "timed out");
        std::thread::sleep(Duration::from_millis(5));
        old.ui.run_steps(1);
        new.ui.run_steps(1);
    }
}

fn files(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

fn open_first(dir: &Path, password: &str) -> Account {
    let keys = KeyFile::load(dir).unwrap().unwrap();
    let Some(Opened::Account { index: 0, key }) = keys.open(password).unwrap() else {
        panic!("not the password of the first account");
    };
    Account::open(dir, 0, &key).unwrap().unwrap()
}
