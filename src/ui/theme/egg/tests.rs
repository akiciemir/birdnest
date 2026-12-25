use super::*;

#[test]
fn speckles_stay_on_the_egg() {
    let outline = egg_outline();
    assert!(holds(&outline, pos2(50.0, 70.0)));
    for outside in [pos2(5.0, 5.0), pos2(97.0, 120.0), pos2(50.0, 0.0)] {
        assert!(!holds(&outline, outside));
    }
}
