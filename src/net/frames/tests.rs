use super::*;
use crate::chat::Frame;

#[test]
fn takes_only_complete_frames() {
    let frames = [
        Frame::Hello {
            version: 1,
            hidden: false,
            reach: Vec::new(),
        },
        Frame::DeleteChat { id: [7; 16] },
    ];
    let mut out = Outgoing::default();
    for frame in &frames {
        out.put(frame).unwrap();
    }
    let mut inbox = Vec::new();
    let mut taken: Vec<Frame> = Vec::new();
    for byte in out.bytes {
        inbox.push(byte);
        taken.extend(take_frame(&mut inbox, MAX_FRAME).unwrap());
    }
    assert_eq!(taken, frames);
    assert!(inbox.is_empty());
}

#[test]
fn limits_the_length() {
    let announced = |length: usize| {
        let mut inbox = (length as u32).to_le_bytes().to_vec();
        take_frame::<Frame>(&mut inbox, MAX_FRAME)
    };
    assert_eq!(announced(MAX_FRAME), Ok(None));
    assert_eq!(announced(MAX_FRAME + 1), Err(BAD_FRAME));
}
