use eframe::egui::accesskit::Role;
use eframe::egui::{Key, Modifiers};
use iroh::SecretKey;

use super::*;
use birdnest::chat::{MAX_CHARS, State};
use birdnest::store::Mode;

#[test]
fn send_shows_waiting() {
    let mut window = Window::open(Mode::Normal, |account| {
        add(account, "Ayşe", None);
    });
    let t = window.t();
    window.click_what_mentions("Ayşe");
    // The field has the focus already.
    window.write("Akşam 8");
    window.press(Modifiers::SHIFT, Key::Enter);
    window.write("gibi");
    assert!(!window.mentions(t.waiting));
    window.press(Modifiers::NONE, Key::Enter);
    assert!(window.mentions("Akşam 8\ngibi\n"));
    assert!(window.mentions(t.waiting));

    // An empty message is not sent.
    window.write("  ");
    window.press(Modifiers::NONE, Key::Enter);
    window.click(t.lock);
    let account = open_first(&window.dir, MAIN);
    let contact = account.contacts().unwrap()[0].id;
    let messages = account.messages(&contact).unwrap();
    let messages: Vec<_> = messages
        .iter()
        .map(|m| (m.text.as_str(), m.state))
        .collect();
    assert_eq!(messages, [("Akşam 8\ngibi", State::Waiting)]);
}

#[test]
fn too_long_text_stays() {
    let mut window = Window::open(Mode::Normal, |account| {
        add(account, "Ayşe", None);
    });
    let t = window.t();
    window.click_what_mentions("Ayşe");
    window.write(&"a".repeat(MAX_CHARS + 1));
    let warning = t.too_long.replace("{n}", "1");
    assert!(window.shows(&warning));
    window.write("a");
    assert!(
        window.shows(&t.too_long.replace("{n}", "2")),
        "still in the field"
    );
    window.press(Modifiers::NONE, Key::Backspace);
    window.press(Modifiers::NONE, Key::Enter);
    window.click(t.send);
    assert!(!window.mentions(t.waiting));
    assert!(window.shows(&warning));

    // One less is fine.
    window.fill(t.message, &"a".repeat(MAX_CHARS));
    assert!(!window.shows(&warning));
    window.press(Modifiers::NONE, Key::Enter);
    assert!(window.mentions(t.waiting));
}

#[test]
fn locked_chat_hides_text() {
    let (mut window, friend, own) = window_with_friend(Mode::Safe);
    let t = window.t();
    friend.send(own, "Anahtar saksının altında");
    let count = t.new_messages.replace("{n}", "1");
    window.wait("the message", |w| w.mentions(&count));
    window.click_what_mentions("Ayşe");
    assert!(window.shows(t.locked_title));
    assert!(!window.mentions("saksı"));

    window.fill(t.chat_password, "not the password");
    window.click(t.open_chat);
    assert!(window.shows(t.wrong_password));
    assert!(!window.mentions("saksı"));
    window.fill(t.chat_password, CHAT);
    window.click(t.open_chat);
    assert!(window.mentions("Anahtar saksının altında\n"));
    window.wait("the message is read", |w| !w.mentions(&count));

    window.write("Yarım kalan yazı");
    window.click(t.chat_menu);
    // As a screen reader does it. The menu closes all the same.
    window.ui.get_by_label(t.lock_chat).click_accesskit();
    window.settle();
    assert!(!window.shows(t.remove_contact));
    assert!(window.shows(t.locked_title));
    assert!(!window.mentions("saksı"));
    window.fill(t.chat_password, CHAT);
    window.click(t.open_chat);
    assert!(window.mentions("saksı"));
    let draft = window.ui.get_by_role(Role::MultilineTextInput);
    assert_eq!(draft.accesskit_node().value().unwrap_or_default(), "");
}

#[test]
fn talks_with_a_friend() {
    let (mut window, friend, own) = window_with_friend(Mode::Normal);
    let t = window.t();
    window.click_what_mentions("Ayşe");
    window.wait("the friend is near", |w| w.shows(t.is_near));
    window.write("Geliyor musun?");
    window.press(Modifiers::NONE, Key::Enter);
    window.wait("the delivery", |w| w.mentions(t.delivered));
    assert_eq!(friend.messages(own)[0].0, "Geliyor musun?");
    friend.send(own, "Evet");
    window.wait("the answer", |w| w.mentions("Evet\n"));

    // Deleting reaches the friend. A chat is only deleted after a question.
    window.click_what_mentions("Evet\n");
    window.click(t.delete_message);
    window.wait("the friend loses one", |_| friend.messages(own).len() == 1);
    window.click(t.chat_menu);
    window.click(t.delete_chat);
    assert!(window.shows(t.delete_chat_title));
    window.click(t.cancel);
    assert!(window.mentions("Geliyor musun?\n"));
    window.click(t.chat_menu);
    window.click(t.delete_chat);
    window.click(t.delete_chat);
    assert!(!window.mentions("Geliyor musun?"));
    window.wait("the friend loses all", |_| friend.messages(own).is_empty());

    window.click(t.chat_menu);
    window.click(t.remove_contact);
    window.click(t.remove_contact);
    assert!(!window.mentions("Ayşe"));
    assert!(window.shows(t.no_contacts));
}

/// One side has lost its account, the other one still has the contact.
#[test]
fn pairs_again_and_talks() {
    let (ayse, deniz) = (SecretKey::generate(), SecretKey::generate());
    let mut old = Window::open_with(&deniz, Mode::Normal, |account| {
        let session = sessions().0;
        account
            .put_contact(ayse.public(), "Ayşe", session, None)
            .unwrap();
    });
    let mut new = Window::open_with(&ayse, Mode::Safe, |_| {});
    old.known.set_endpoint_info(new.ui.state().addr().unwrap());
    new.known.set_endpoint_info(old.ui.state().addr().unwrap());

    let t = old.t();
    for window in [&mut old, &mut new] {
        window.click(t.add_contact);
        assert!(window.shows(t.nearby_title));
    }
    both(&mut old, &mut new, &|old, new| {
        old.shows(t.add_again) && new.shows(t.add)
    });
    new.click(t.add);
    both(&mut old, &mut new, &|old, new| {
        old.shows(t.number_question) && new.shows(t.number_question)
    });
    let number = |window: &Window| {
        let labels = window.ui.get_all_by_role(Role::Label);
        let texts = labels.filter_map(|label| label.accesskit_node().value());
        let is_number = |text: &String| text.chars().all(|c| c.is_ascii_digit() || c == ' ');
        texts.into_iter().find(is_number).expect("a number")
    };
    assert_eq!(number(&old), number(&new));

    // The first try ends because one of them says no.
    old.click(t.different);
    assert!(old.shows(t.number_differed));
    both(&mut old, &mut new, &|_, new| new.shows(t.pairing_failed));
    new.click(t.add);
    both(&mut old, &mut new, &|old, new| {
        old.shows(t.number_question) && new.shows(t.number_question)
    });
    old.click(t.same);
    assert!(old.shows(t.confirm_wait_text));
    // A Safe account needs a password for the chat.
    new.click(t.same);
    new.fill(t.new_password, "too short");
    new.fill(t.again, "too short");
    new.click(t.next);
    assert!(new.shows(t.too_short));
    new.new_password(CHAT);
    new.click(t.next);
    both(&mut old, &mut new, &|old, new| {
        old.shows(t.message) && new.shows(t.message)
    });

    new.fill(t.message, "Yine ben");
    new.click(t.send);
    both(&mut old, &mut new, &|old, new| {
        old.mentions("Yine ben\n") && new.mentions(t.delivered)
    });
}

#[test]
fn contacts_can_be_searched() {
    let mut window = Window::open(Mode::Normal, |account| {
        for name in ["Şule", "Cem"] {
            add(account, name, None);
        }
    });
    let t = window.t();
    window.fill(t.find_contact, "sule");
    assert!(window.mentions("Şule") && !window.mentions("Cem"));
    window.fill(t.find_contact, "Mert");
    assert!(window.shows(t.nobody_found));
}

#[test]
fn older_messages_come_on_request() {
    let mut window = Window::open(Mode::Normal, |account| {
        let id = add(account, "Ayşe", None);
        for number in 0..205 {
            account.send(&id, &format!("Mesaj {number}.")).unwrap();
        }
    });
    let t = window.t();
    window.click_what_mentions("Ayşe");
    assert!(window.mentions("Mesaj 204.") && window.mentions("Mesaj 5."));
    assert!(!window.mentions("Mesaj 4."));
    window.ui.get_by_label(t.older).click_accesskit();
    window.settle();
    assert!(window.mentions("Mesaj 0."));
    assert!(!window.shows(t.older));
}

#[test]
fn secret_message_is_read_once() {
    let (mut window, friend, own) = window_with_friend(Mode::Secret);
    let t = window.t();
    window.click_what_mentions("Ayşe");
    window.fill(t.chat_password, CHAT);
    window.click(t.open_chat);
    assert!(window.shows(t.goes_when_you_meet));
    friend.send(own, "Anahtar saksının altında");
    window.wait("the message", |w| w.mentions(t.secret_covered));
    assert!(!window.mentions("saksı"));
    window.wait("the delivery", |_| {
        friend.messages(own)[0].1 == State::Delivered
    });

    window.click_what_mentions(t.secret_covered);
    assert!(window.mentions("Anahtar saksının altında\n"));
    assert!(window.mentions(&t.disappears.replace("{n}", "30")));
    window.wait("the friend loses it", |_| friend.messages(own).is_empty());
    assert!(window.mentions("saksı"));

    // Another screen and back.
    window.click(t.settings);
    window.click_what_mentions("Ayşe");
    assert!(!window.mentions("saksı"));
    assert!(!window.mentions(t.secret_covered));
}
