use std::sync::atomic::Ordering;
use std::time::Duration;

use iroh::EndpointId;
use iroh::endpoint::{Connection, ConnectionError, VarInt};
use sha2::{Digest, Sha256};
use tokio::time;
use vodozemac::Curve25519PublicKey;
use vodozemac::olm::{OlmMessage, SessionConfig};
use vodozemac::sas::{EstablishedSas, Sas};
use zeroize::Zeroizing;

use super::line::{Line, soon};
use super::{Agreed, Answer, Confirmation, Nearby, PairEvent, Step, clean};
use crate::net::{BAD_FRAME, DUPLICATE, FAILED, NetEvent, Shared, encode};

pub fn commitment(key: &[u8; 32], caller: &EndpointId, called: &EndpointId) -> [u8; 32] {
    let hash = Sha256::new()
        .chain_update(key)
        .chain_update(caller.as_bytes())
        .chain_update(called.as_bytes());
    hash.finalize().into()
}

pub(super) fn number(
    sas: &EstablishedSas,
    [caller, called]: [&EndpointId; 2],
    [caller_key, called_key]: [Curve25519PublicKey; 2],
) -> [u16; 3] {
    let (caller_key, called_key) = (caller_key.to_base64(), called_key.to_base64());
    let info = format!("BIRDNEST_SAS|{caller}|{called}|{caller_key}|{called_key}");
    sas.bytes(&info).decimals().into()
}

/// Somebody who has selected us in their list.
pub(super) struct Call {
    pub(super) line: Line,
    name: String,
}

/// `None` if the peer only wanted the name.
pub(super) async fn answer(
    connection: Connection,
    own_name: String,
    patience: Duration,
) -> Option<Call> {
    let answer = soon(patience, async {
        let (send, recv) = connection.accept_bi().await.map_err(|_| BAD_FRAME)?;
        let mut line = Line {
            connection: connection.clone(),
            send,
            recv,
            inbox: Vec::new(),
            patience,
        };
        let name = match line.hear().await? {
            Step::Look => None,
            Step::Start { name } => Some(clean(&name).ok_or(BAD_FRAME)?),
            _ => return Err(BAD_FRAME),
        };
        line.say(&Step::Name(own_name)).await?;
        if name.is_none() {
            // Closing now could overtake the name.
            connection.closed().await;
        }
        Ok(name.map(|name| Call { line, name }))
    });
    answer.await.unwrap_or_else(|code| {
        connection.close(code, b"");
        None
    })
}

pub(super) async fn finish(
    agreed: Result<Agreed, VarInt>,
    connection: &Connection,
    patience: Duration,
) -> Option<Agreed> {
    let code = match agreed {
        Ok(agreed) => return Some(agreed),
        Err(code) => code,
    };
    if let Some(ConnectionError::ApplicationClosed(reason)) = connection.close_reason()
        && reason.error_code == DUPLICATE
    {
        // The call of the peer is on its way and replaces this one.
        time::sleep(patience).await;
    }
    connection.close(code, b"");
    None
}

/// Shows the number and waits for the user. The password is checked before the peer
/// learns of the confirmation, because the peer stores the contact first.
async fn compare(
    with: &Nearby,
    number: [u16; 3],
    connection: &Connection,
    shared: &Shared,
    confirmed: Confirmation,
) -> Result<Option<Zeroizing<String>>, VarInt> {
    let with = with.clone();
    confirmed.shown.store(true, Ordering::Relaxed);
    shared.tell(NetEvent::Pair(PairEvent::Number { with, number }));
    let password = tokio::select! {
        password = confirmed.answer => password.map_err(|_| FAILED)?,
        _ = connection.closed() => return Err(BAD_FRAME),
    };
    let password_text = password.as_ref().map(|p| p.as_str());
    let mut account = shared.account()?;
    let checked = account.check_chat_password(&connection.remote_id(), password_text);
    checked.map_err(|_| FAILED)?;
    Ok(password)
}

/// `name` is what the peer has answered to `Start`.
pub(super) async fn calling(
    mut line: Line,
    name: String,
    own: EndpointId,
    shared: &Shared,
    confirmed: Confirmation,
) -> Result<Agreed, VarInt> {
    let peer = line.connection.remote_id();
    let Step::Commit(commit) = line.hear_soon().await? else {
        return Err(BAD_FRAME);
    };
    let sas = Sas::new();
    let own_key = sas.public_key();
    line.say(&Step::Key(own_key.to_bytes())).await?;
    let key = line.hear_key().await?;
    if commitment(&key, &own, &peer) != commit {
        return Err(BAD_FRAME);
    }
    let key = Curve25519PublicKey::from_bytes(key);
    let sas = sas.diffie_hellman(key).map_err(|_| BAD_FRAME)?;
    let number = number(&sas, [&own, &peer], [own_key, key]);
    let with = Nearby { id: peer, name };
    let chat_password = compare(&with, number, &line.connection, shared, confirmed).await?;

    line.say(&Step::Confirm).await?;
    let Step::OlmKeys { identity, one_time } = line.hear().await? else {
        return Err(BAD_FRAME);
    };
    let (mut session, identity) = {
        let account = shared.account()?;
        let olm = account.olm();
        let session = olm.create_outbound_session(
            SessionConfig::version_1(),
            Curve25519PublicKey::from_bytes(identity),
            Curve25519PublicKey::from_bytes(one_time),
        );
        (session.map_err(|_| BAD_FRAME)?, olm.curve25519_key())
    };
    let (_, body) = session.encrypt("").map_err(|_| FAILED)?.to_parts();
    line.say(&Step::Opening {
        identity: identity.to_bytes(),
        body,
    })
    .await?;
    let Step::Reply(reply) = line.hear_soon().await? else {
        return Err(BAD_FRAME);
    };
    let reply = OlmMessage::from_parts(NORMAL, &reply).map_err(|_| BAD_FRAME)?;
    session.decrypt(&reply).map_err(|_| BAD_FRAME)?;
    Ok(Agreed {
        with,
        session,
        chat_password,
        connection: line.connection,
        answer: None,
    })
}

/// Olm message types.
const PRE_KEY: usize = 0;
const NORMAL: usize = 1;

pub(super) async fn called(
    Call { mut line, name }: Call,
    own: EndpointId,
    shared: &Shared,
    confirmed: Confirmation,
) -> Result<Agreed, VarInt> {
    let peer = line.connection.remote_id();
    let sas = Sas::new();
    let own_key = sas.public_key();
    let commit = commitment(own_key.as_bytes(), &peer, &own);
    line.say(&Step::Commit(commit)).await?;
    let key = Curve25519PublicKey::from_bytes(line.hear_key().await?);
    line.say(&Step::Key(own_key.to_bytes())).await?;
    let sas = sas.diffie_hellman(key).map_err(|_| BAD_FRAME)?;
    let number = number(&sas, [&peer, &own], [key, own_key]);
    let with = Nearby { id: peer, name };
    let chat_password = compare(&with, number, &line.connection, shared, confirmed).await?;

    let Step::Confirm = line.hear().await? else {
        return Err(BAD_FRAME);
    };
    // A copy, so that a one-time key of a cancelled pairing is stored nowhere.
    let mut olm = shared.account()?.olm_copy();
    olm.generate_one_time_keys(1);
    let one_time = *olm.one_time_keys().values().next().ok_or(FAILED)?;
    line.say(&Step::OlmKeys {
        identity: olm.curve25519_key().to_bytes(),
        one_time: one_time.to_bytes(),
    })
    .await?;
    let Step::Opening { identity, body } = line.hear_soon().await? else {
        return Err(BAD_FRAME);
    };
    let Ok(OlmMessage::PreKey(opening)) = OlmMessage::from_parts(PRE_KEY, &body) else {
        return Err(BAD_FRAME);
    };
    let identity = Curve25519PublicKey::from_bytes(identity);
    let created = olm.create_inbound_session(SessionConfig::version_1(), identity, &opening);
    let mut session = created.map_err(|_| BAD_FRAME)?.session;
    let (_, reply) = session.encrypt("").map_err(|_| FAILED)?.to_parts();
    let Line {
        connection, send, ..
    } = line;
    Ok(Agreed {
        with,
        session,
        chat_password,
        connection,
        answer: Some(Answer {
            olm,
            send,
            reply: encode(&Step::Reply(reply))?,
        }),
    })
}
