use std::fs;
use std::path::Path;

use eframe::egui::{self, Key, Modifiers, vec2};
use iroh::SecretKey;

use super::*;
use birdnest::config::{Config, Theme};
use birdnest::i18n::Lang;
use birdnest::keys::hello::HelloError;
use birdnest::store::Mode;

/// Writes pictures of the screens to target/screens.
#[test]
#[ignore = "for looking at the screens"]
fn screenshots() {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/screens");
    fs::create_dir_all(&target).unwrap();
    for (language, theme) in [(Lang::Tr, Theme::Dark), (Lang::En, Theme::Light)] {
        let config = Config {
            language,
            theme,
            ..Config::default()
        };
        let say = |tr: &'static str, en: &'static str| match language {
            Lang::Tr => tr,
            Lang::En => en,
        };
        let shot = |window: &mut Window, name: &str| {
            window.ui.event(egui::Event::PointerGone);
            window.ui.run_steps(2);
            let image = window.ui.render().unwrap();
            let file = format!("{name}-{language:?}.png").to_lowercase();
            image.save(target.join(file)).unwrap();
        };

        let mut window = Window::new();
        fs::create_dir(&window.dir).unwrap();
        config.save(&window.dir).unwrap();
        window.restart();
        let t = window.t();
        shot(&mut window, "1-name");
        window.fill(t.name_label, "Ayşe");
        window.click(t.next);
        shot(&mut window, "2-words");
        window.click(t.written);
        window.new_password("short");
        window.click(t.next);
        shot(&mut window, "3-recovery");
        window.new_password(RECOVERY);
        window.click(t.next);
        shot(&mut window, "4-number");
        window.click(t.written);
        window.new_password(MAIN);
        window.click(t.next);
        shot(&mut window, "5-wipe");

        let mut window = Window::with_accounts(&[("Ayşe", MAIN)]);
        config.save(&window.dir).unwrap();
        window.restart();
        shot(&mut window, "6-login");
        window.log_in("wrong password");
        shot(&mut window, "7-wrong");
        window.log_in(MAIN);
        shot(&mut window, "8-open");
        fs::write(window.dir.join("keys.bin"), "damaged").unwrap();
        window.restart();
        shot(&mut window, "9-damaged");

        let mut window = Window::new();
        fs::create_dir(&window.dir).unwrap();
        config.save(&window.dir).unwrap();
        window.hello.fail(Some(HelloError::Unavailable));
        window.restart();
        let t = window.t();
        window.wait("Windows Hello", |w| w.shows(t.secret.mode_off));
        for (size, name) in [
            (vec2(1040.0, 680.0), "21-secret-off"),
            (vec2(760.0, 560.0), "22-secret-off-small"),
        ] {
            window.ui.set_size(size);
            window.settle();
            shot(&mut window, name);
        }
        window.hello.fail(None);
        window.restart();
        secret::choose_secret(&mut window);
        shot(&mut window, "23-secret-chosen");
        let words = secret::set_up_secret(&mut window);
        window.restart();
        window.hello.fail(Some(HelloError::Refused));
        window.log_in(MAIN);
        shot(&mut window, "24-hello-refused");
        window.hello.fail(Some(HelloError::Gone));
        window.click(t.secret.try_again);
        window.ui.set_size(vec2(760.0, 560.0));
        window.settle();
        shot(&mut window, "25-hello-gone-small");
        window.click(t.secret.use_sheet);
        window.fill(t.words_label, &words);
        window.fill(t.step_recovery, "another password");
        window.click(t.login_open);
        shot(&mut window, "26-sheet-small");
        window.ui.set_size(vec2(1040.0, 680.0));
        window.settle();
        shot(&mut window, "27-sheet");

        for mode in [Mode::Normal, Mode::Safe] {
            let secret = SecretKey::generate();
            let (ours, theirs) = sessions();
            let cloud = Cloud::default();
            let friend = Friend::of(&secret, theirs, &cloud);
            let (to_ece, of_ece) = sessions();
            let ece = Friend::of(&secret, of_ece, &cloud);
            let password = (mode == Mode::Safe).then_some(CHAT);
            let mut window = Window::open_under(cloud, &secret, mode, |account| {
                let id = add(account, "Mert", password);
                account.send(&id, "1").unwrap();
                account.send(&id, "2").unwrap();
                add(account, "Ali Kaya", password);
                account
                    .put_contact(ece.id, "Ece", to_ece, password)
                    .unwrap();
                let session = account.put_contact(friend.id, "Ayşe", ours, password);
                session.unwrap();
            });
            config.save(&window.dir).unwrap();
            window.restart();
            window.log_in(MAIN);
            let own = secret.public();
            window.known.set_endpoint_info(friend.net.addr().unwrap());
            let addr = window.ui.state().addr().unwrap();
            friend.known.set_endpoint_info(addr.clone());
            ece.known.set_endpoint_info(addr);
            window.known.set_endpoint_info(ece.net.addr().unwrap());
            if mode == Mode::Safe {
                friend.send(own, "Bunu kimse görmemeli");
                window.wait("the message", |w| {
                    w.mentions(&t.new_messages.replace("{n}", "1"))
                });
                window.click_what_mentions("Ayşe");
                shot(&mut window, "11-locked");
                continue;
            }
            let photos = say(
                "Fotoğrafları yarın getiririm",
                "I'll bring the photos tomorrow",
            );
            ece.send(own, photos);
            window.wait("the message of Ece", |w| w.mentions(photos));
            window.click_what_mentions("Ayşe");
            let evening = say("Akşam geliyor musun?", "Are you coming tonight?");
            friend.send(own, evening);
            window.wait("the message", |w| w.mentions(&format!("{evening}\n")));
            window.write(say(
                "Evet, 8 gibi oradayım. Yolda bir şey alayım mı?",
                "Yes, around 8. Should I get anything on the way?",
            ));
            window.press(Modifiers::NONE, Key::Enter);
            window.wait("the delivery", |w| w.mentions(t.delivered));
            let bread = say(
                "Ekmek yeter. Mert de gelecek, ona da haber ver. Çocuklar için de küçük bir şey bulursan sevinirler.",
                "Bread is enough. Mert is coming too, let him know. If you find something small for the kids, they'd love it.",
            );
            friend.send(own, bread);
            window.wait("the message", |w| w.mentions(&format!("{bread}\n")));
            friend.net.stop();
            window.wait("the friend is away", |w| w.shows(t.is_away));
            window.write(say("Anahtar sende mi?", "Do you have the key?"));
            window.press(Modifiers::NONE, Key::Enter);
            shot(&mut window, "chat");
            window.write("Yarım kalan bir yazı\nikinci satırıyla");
            shot(&mut window, "10-chat");
            window.ui.set_size(vec2(760.0, 560.0));
            window.settle();
            shot(&mut window, "10-chat-small");
            window.click(t.chat_menu);
            shot(&mut window, "12-menu");
            window.click(t.delete_chat);
            shot(&mut window, "13-question");
            window.click(t.cancel);
            window.click_what_mentions(&format!("{bread}\n"));
            shot(&mut window, "12-message-menu");
            window.click(t.settings);
            shot(&mut window, "14-settings-small");
            window.ui.set_size(vec2(1040.0, 680.0));
            window.settle();
            shot(&mut window, "14-settings");
            window.click(t.change_wipe);
            window.click(t.save);
            shot(&mut window, "15-password");
            window.click(t.cancel);
            window.click(t.add_contact);
            shot(&mut window, "16-nobody");
            window.fill(t.far.their_code, "bn1something");
            window.ui.get_by_label(t.far.call).click_accesskit();
            window.settle();
            window.ui.set_size(vec2(760.0, 560.0));
            window.settle();
            shot(&mut window, "16-far-small");
            let code = birdnest::pair::ContactCode {
                id: stranger(),
                onion: [1; 32],
            };
            window.fill(t.far.their_code, &code.to_string());
            window.ui.get_by_label(t.far.call).click_accesskit();
            window.settle();
            shot(&mut window, "16-calling-small");
        }

        let (ayse, deniz) = (SecretKey::generate(), SecretKey::generate());
        let mut old = Window::open_with(&deniz, Mode::Normal, |account| {
            let session = sessions().0;
            account
                .put_contact(ayse.public(), "Ayşe", session, None)
                .unwrap();
        });
        let mut new = Window::open_with(&ayse, Mode::Safe, |_| {});
        for window in [&mut old, &mut new] {
            config.save(&window.dir).unwrap();
            window.restart();
            window.log_in(MAIN);
            window.click(t.add_contact);
        }
        old.known.set_endpoint_info(new.ui.state().addr().unwrap());
        new.known.set_endpoint_info(old.ui.state().addr().unwrap());
        both(&mut old, &mut new, &|old, new| {
            old.shows(t.add_again) && new.shows(t.add)
        });
        shot(&mut new, "17-nearby");
        new.click(t.add);
        both(&mut old, &mut new, &|old, new| {
            old.shows(t.number_question) && new.shows(t.number_question)
        });
        shot(&mut old, "18-number");
        old.click(t.same);
        shot(&mut old, "19-wait");
        new.ui.set_size(vec2(760.0, 560.0));
        new.settle();
        new.click(t.same);
        new.new_password("short");
        new.click(t.next);
        shot(&mut new, "20-chat-password-small");
    }
}
