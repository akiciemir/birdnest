mod list;
mod steps;

use eframe::egui::Ui;
use iroh::EndpointId;
use steps::{compare, wait};

use crate::i18n::Texts;
use crate::pair::{ContactCode, Nearby, NotACode, PairEvent};
use crate::store::Mode;
use crate::ui::form::{NewPassword, Secret};
use crate::ui::{Refusal, forget_typing, page};

/// What the network or the account has to do.
pub(crate) enum Move {
    Close,
    Call(EndpointId),
    CallFar(ContactCode),
    Cancel,
    /// With the password of a new locked chat.
    Confirm(EndpointId, Option<Secret>),
    /// With the password of a chat that is locked.
    Unlock(EndpointId, Secret),
}

/// The screen for adding a contact. Others see this device while it is open.
#[derive(Default)]
pub(crate) struct Pairing {
    nearby: Vec<Nearby>,
    step: Step,
    /// How the last attempt ended.
    notice: Option<&'static str>,
    their_code: String,
    code_error: Option<&'static str>,
}

#[derive(Default)]
enum Step {
    #[default]
    List,
    Calling(Nearby),
    CallingFar(EndpointId),
    Compare(Nearby, [u16; 3]),
    Password(Nearby, Form),
    /// The other side has to confirm too.
    Confirmed(Nearby),
}

/// How others find this device while the screen is open.
pub(crate) struct Reached {
    pub(crate) lan: bool,
    /// `None` without Tor.
    pub(crate) code: Option<ContactCode>,
}

/// For the password of a chat.
struct Form {
    /// The chat exists already, so only `first` is asked for.
    exists: bool,
    password: NewPassword,
    error: Option<&'static str>,
    fresh: bool,
}

enum Choice {
    Close,
    Call(Nearby),
    CallFar,
    CopyCode,
    Cancel,
    Different,
    Same,
    Password,
}

impl Pairing {
    pub(crate) fn heard(&mut self, event: PairEvent, t: &'static Texts) {
        match event {
            PairEvent::Nearby(nearby) => self.nearby = nearby,
            PairEvent::Number { with, number } => {
                self.step = Step::Compare(with, number);
                self.notice = None;
            }
            PairEvent::Failed => {
                self.step = Step::List;
                self.notice = Some(t.pairing_failed);
            }
            PairEvent::Done(_) => {}
        }
    }

    /// The answer to `Move::Unlock`. Returns whether to confirm now.
    pub(crate) fn unlocked(
        &mut self,
        id: EndpointId,
        refusal: Option<Refusal>,
        t: &'static Texts,
    ) -> bool {
        let Step::Password(with, form) = &mut self.step else {
            return false;
        };
        if with.id != id {
            return false;
        }
        if let Some(refusal) = refusal {
            form.error = Some(refusal.text(t));
            form.fresh = true;
            return false;
        }
        self.step = Step::Confirmed(with.clone());
        true
    }

    pub(crate) fn needs_whole_window(&self) -> bool {
        !matches!(self.step, Step::List)
    }

    /// `is_locked` is `None` for somebody who is no contact.
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        t: &'static Texts,
        (own, mode): (EndpointId, Mode),
        reached: &Reached,
        is_locked: impl Fn(EndpointId) -> Option<bool>,
        busy: bool,
    ) -> Option<Move> {
        let mut choice = None;
        page(ui, |ui| {
            choice = match &mut self.step {
                Step::List => {
                    let is_known = |id| is_locked(id).is_some();
                    self.list(ui, t, reached, is_known)
                }
                Step::Calling(with) => {
                    let title = t.calling.replace("{name}", &with.name);
                    wait(ui, t, &with.id, &title, "")
                }
                Step::CallingFar(id) => wait(ui, t, id, t.far.calling, t.far.calling_text),
                Step::Confirmed(with) => {
                    let title = t.confirm_wait.replace("{name}", &with.name);
                    wait(ui, t, &with.id, &title, t.confirm_wait_text)
                }
                Step::Compare(with, number) => compare(ui, t, own, with, *number),
                Step::Password(with, form) => form.show(ui, t, with, busy),
            };
        });
        self.follow(ui, t, mode, reached, is_locked, choice?)
    }

    fn follow(
        &mut self,
        ui: &Ui,
        t: &'static Texts,
        mode: Mode,
        reached: &Reached,
        is_locked: impl Fn(EndpointId) -> Option<bool>,
        choice: Choice,
    ) -> Option<Move> {
        match choice {
            Choice::Close => return Some(Move::Close),
            Choice::Call(with) => {
                let id = with.id;
                self.step = Step::Calling(with);
                self.notice = None;
                return Some(Move::Call(id));
            }
            Choice::CopyCode => {
                if let Some(code) = &reached.code {
                    ui.ctx().copy_text(code.to_string());
                    self.notice = Some(t.far.copied);
                }
                return None;
            }
            Choice::CallFar => {
                self.notice = None;
                let code = match self.their_code.parse::<ContactCode>() {
                    Ok(code) if reached.code.as_ref() != Some(&code) => code,
                    Ok(_) => return self.refuse(t.far.own_code),
                    Err(NotACode) => return self.refuse(t.far.not_a_code),
                };
                self.code_error = None;
                self.step = Step::CallingFar(code.id);
                return Some(Move::CallFar(code));
            }
            Choice::Cancel | Choice::Different => {
                self.step = Step::List;
                self.notice = matches!(choice, Choice::Different).then_some(t.number_differed);
                forget_typing(ui.ctx());
                return Some(Move::Cancel);
            }
            Choice::Same | Choice::Password => {}
        }
        let (go, next) = match &mut self.step {
            Step::Compare(with, _) => {
                let exists = is_locked(with.id);
                if mode.has_chat_passwords() && exists != Some(false) {
                    let form = Form {
                        exists: exists.is_some(),
                        password: NewPassword::of_chat(mode == Mode::Secret),
                        error: None,
                        fresh: true,
                    };
                    (None, Step::Password(with.clone(), form))
                } else {
                    let go = Move::Confirm(with.id, None);
                    (Some(go), Step::Confirmed(with.clone()))
                }
            }
            Step::Password(with, form) => {
                let password = form.password.first.clone();
                form.error = None;
                if form.exists {
                    form.password = NewPassword::default();
                    forget_typing(ui.ctx());
                    return (!password.is_empty()).then_some(Move::Unlock(with.id, password));
                }
                if let Err(error) = form.password.check(t) {
                    form.error = Some(error);
                    return None;
                }
                forget_typing(ui.ctx());
                let go = Move::Confirm(with.id, Some(password));
                (Some(go), Step::Confirmed(with.clone()))
            }
            Step::List | Step::Calling(_) | Step::CallingFar(_) | Step::Confirmed(_) => {
                return None;
            }
        };
        self.step = next;
        go
    }

    fn refuse(&mut self, error: &'static str) -> Option<Move> {
        self.code_error = Some(error);
        None
    }
}
