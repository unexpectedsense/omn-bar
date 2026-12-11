//! The battery's headless states: the readings the snapshot scenes pin.

use super::{Reading, State, Status};

pub(crate) fn scene_85(state: &mut State) {
    state.reading = Some(Reading {
        capacity: 85,
        status: Status::Discharging,
        power: 6.2,
    });
}

pub(crate) fn scene_15(state: &mut State) {
    state.reading = Some(Reading {
        capacity: 15,
        status: Status::Discharging,
        power: 5.4,
    });
}

pub(crate) fn scene_5(state: &mut State) {
    state.reading = Some(Reading {
        capacity: 5,
        status: Status::Discharging,
        power: 4.8,
    });
}

pub(crate) fn scene_charging(state: &mut State) {
    state.reading = Some(Reading {
        capacity: 42,
        status: Status::Charging,
        power: 18.4,
    });
}

pub(crate) fn scene_plugged(state: &mut State) {
    state.reading = Some(Reading {
        capacity: 80,
        status: Status::Plugged,
        power: 0.0,
    });
}

pub(crate) fn scene_full(state: &mut State) {
    state.reading = Some(Reading {
        capacity: 100,
        status: Status::Full,
        power: 0.0,
    });
}
