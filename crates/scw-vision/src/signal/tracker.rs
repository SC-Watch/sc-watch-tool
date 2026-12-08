//! The tracker: IRIS 2.3's ScanWorker.SearchMining (find and lock the box
//! in the search area) and MiningWorker (follow the locked box in a window
//! round where it should be, read it when a read is due, keep the label's
//! value, colours and place), fed one capture at a time.

use crate::image::{Image, Rect};

use super::boxread::CAP_SHARE;
use super::corners::{BoxCorners, Point2d};
use super::finder::MiningModels;
use super::ink::BoxInk;
use super::place::LabelPlace;
use super::pose::{BoxPoseFilter, HudFov};
use super::reader::{
    Expected, MiningSignalReader, SignalRead, SignalState, boundary_area, search_area,
    to_window_rect, track_window,
};
use super::state::{LabelColours, MiningLabelState, MiningState};
use super::{Bgr, MiningBoundary, MiningSettings, MiningTable, clamp};

/// What the overlay shows (IRIS's `MiningLabelItem`): the label, sized
/// from the box's digits, in the HUD's colours.
#[derive(Clone, Debug, PartialEq)]
pub struct MiningLabel {
    pub text: String,
    pub digit_height: f64,
    pub text_colour: Bgr,
    pub back_colour: Bgr,
}

/// What one capture did.
#[derive(Clone, Debug, PartialEq)]
pub enum MiningEvent {
    /// Nothing locked and nothing found: the search's look.
    Searching(SignalRead),
    /// The box found and locked on: the read, and its label if the table
    /// names it.
    Locked(SignalRead, Option<String>),
    /// A tracked look; `changed` when the label's text, colours or place
    /// changed.
    Tracked { read: SignalRead, changed: bool },
    /// The box has been gone for the hold time: the lock is over.
    Ended(SignalRead),
}

pub struct MiningTracker {
    pub reader: MiningSignalReader,
    table: MiningTable,
    /// Where to search while nothing is locked: IRIS's tracking boundary,
    /// or the settings' search area when None.
    pub boundary: Option<MiningBoundary>,
    /// The game's vertical field of view (degrees; NaN until known).
    pub game_fov_degrees: f64,
    locked: Option<MiningState>,
    state: Option<MiningLabelState>,
    colours: Option<LabelColours>,
    last: Option<(BoxCorners, f64)>,
    before: Option<(BoxCorners, f64)>,
    pose: BoxPoseFilter,
    place: LabelPlace,
    fov: HudFov,
    ink: BoxInk,
    /// Where the ink put the box's centre on the last look.
    pub ink_centre: Option<Point2d>,
    sent_digit_height: f64,
    last_read_ms: f64,
    state_locked_ms: f64,
    last_frame_ms: f64,
}

impl MiningTracker {
    pub fn new(settings: MiningSettings, models: &MiningModels, table: MiningTable) -> Self {
        Self {
            pose: BoxPoseFilter::new(&settings),
            place: LabelPlace::new(&settings),
            fov: HudFov::new(&settings),
            ink: BoxInk::new(&settings),
            reader: MiningSignalReader::new(settings, models.finder.clone(), models.reader.clone()),
            table,
            boundary: Some(MiningBoundary::default()),
            game_fov_degrees: f64::NAN,
            locked: None,
            state: None,
            colours: None,
            last: None,
            before: None,
            ink_centre: None,
            sent_digit_height: 0.0,
            last_read_ms: f64::NEG_INFINITY,
            state_locked_ms: f64::NAN,
            last_frame_ms: f64::NAN,
        }
    }

    pub fn settings(&self) -> &MiningSettings {
        &self.reader.settings
    }

    /// A new table (an edited mining.txt), used from the next read on.
    pub fn set_table(&mut self, table: MiningTable) {
        self.table = table;
    }

    pub fn table(&self) -> &MiningTable {
        &self.table
    }

    /// The lock, while there is one.
    pub fn locked(&self) -> Option<&MiningState> {
        self.locked.as_ref()
    }

    /// Forgets everything: nothing locked, nothing shown.
    pub fn reset(&mut self) {
        self.locked = None;
        self.forget_lock();
    }

    /// The part of a `width` x `height` window to capture next: the search
    /// area while nothing is locked (ScanWorker.MiningSearchArea), else the
    /// track window round where the box will be (MiningWorker.Prepare) -
    /// `latest_frame_ms` the newest frame's time and `interval_ms` the time
    /// to the next.
    pub fn wanted(&self, width: i32, height: i32, latest_frame_ms: f64, interval_ms: f64) -> Rect {
        let s = &self.reader.settings;
        let area = match &self.locked {
            None => match self.boundary {
                Some(b) => {
                    let b = b.fit();
                    boundary_area(width, height, b.top_px, b.bottom_px, b.width_px)
                }
                None => search_area(width, height, s),
            },
            Some(l) => track_window(
                self.predict(l, latest_frame_ms, interval_ms, height),
                width,
                height,
                s,
            ),
        };
        to_window_rect(area, width, height)
    }

    /// What the overlay should show now (IndexModel.MiningItem).
    pub fn label(&self) -> Option<MiningLabel> {
        let l = self.locked.as_ref()?;
        Some(MiningLabel {
            text: l.label.clone()?,
            digit_height: l.digit_height,
            text_colour: l.text_colour,
            back_colour: l.back_colour,
        })
    }

    /// Where the box is drawn at `now_ms` (IndexModel.MiningBoxAt).
    pub fn box_at(&self, now_ms: f64) -> Option<BoxCorners> {
        let l = self.locked.as_ref()?;
        Some(l.box_at(now_ms, &self.reader.settings))
    }

    /// One capture of `region` (what [`Self::wanted`] asked for) from a
    /// `width` x `height` window, taken at `frame_ms`; `now_ms` paces the
    /// colour changes.
    ///
    /// Not in IRIS, which captures without a break: frames more than the
    /// hold time apart (the overlay paused) end the lock first, as the
    /// box going would have.
    pub fn feed(
        &mut self,
        crop: &Image<u8>,
        region: Rect,
        width: i32,
        height: i32,
        frame_ms: f64,
        now_ms: f64,
    ) -> MiningEvent {
        let gap = frame_ms - self.last_frame_ms;
        if gap > self.reader.settings.hold_ms && self.locked.is_some() {
            self.reset();
        }
        if self.locked.is_some() && frame_ms <= self.last_frame_ms {
            return MiningEvent::Tracked {
                read: SignalRead::nothing(),
                changed: false,
            };
        }
        self.last_frame_ms = frame_ms;
        match self.locked.clone() {
            None => self.search(crop, region, height, frame_ms),
            Some(locked) => self.process(crop, region, width, height, frame_ms, now_ms, locked),
        }
    }

    /// ScanWorker.SearchMining.
    fn search(
        &mut self,
        crop: &Image<u8>,
        region: Rect,
        height: i32,
        frame_ms: f64,
    ) -> MiningEvent {
        let read = self.reader.search(crop, region, height.max(0) as usize);
        if !read.found() {
            return MiningEvent::Searching(read);
        }
        let state = MiningState::from_lock(&read, frame_ms, &self.table);
        let label = state.label.clone();
        self.locked = Some(state);
        MiningEvent::Locked(read, label)
    }

    /// MiningWorker.Expected: where the box should be in this frame - its
    /// last centre led on by its speed over the last two looks - and how
    /// far it may be from there.
    fn expected(&self, locked: &MiningState, frame_ms: f64, window_height: i32) -> Expected {
        let s = &self.reader.settings;
        let wh = window_height as f64;
        let reach = |digit: f64, since_ms: f64| {
            s.track_gate_lines * digit
                + s.track_gate_grow_px_per_ms * wh / 1440.0 * since_ms.max(0.0)
        };
        let Some(last) = self
            .last
            .filter(|_| self.state_locked_ms == locked.locked_ms)
        else {
            return Expected {
                centre: locked.corners.centre(),
                digit_height: locked.digit_height,
                reach: reach(locked.digit_height, frame_ms - locked.locked_ms),
            };
        };
        let centre = last.0.centre();
        let digit = last.0.height() * CAP_SHARE;
        let reach = reach(digit, frame_ms - last.1);
        let Some(before) = self.before.filter(|b| last.1 > b.1) else {
            return Expected {
                centre,
                digit_height: digit,
                reach,
            };
        };
        let span = last.1 - before.1;
        let ahead = (frame_ms - last.1).max(0.0);
        let limit = s.track_height / 4.0 * wh / 1440.0;
        let b = before.0.centre();
        let dx = clamp((centre.x - b.x) / span * ahead, -limit, limit);
        let dy = clamp((centre.y - b.y) / span * ahead, -limit, limit);
        Expected {
            centre: Point2d::new(centre.x + dx, centre.y + dy),
            digit_height: digit,
            reach,
        }
    }

    /// MiningWorker.Predict: where the box will be in the next frame.
    fn predict(
        &self,
        locked: &MiningState,
        latest_frame_ms: f64,
        interval_ms: f64,
        window_height: i32,
    ) -> Point2d {
        let Some(last) = self
            .last
            .filter(|_| self.state_locked_ms == locked.locked_ms)
        else {
            return locked.corners.centre();
        };
        let centre = last.0.centre();
        let Some(before) = self.before.filter(|b| last.1 > b.1) else {
            return centre;
        };
        let s = &self.reader.settings;
        let ahead = (latest_frame_ms - last.1).max(0.0) + interval_ms;
        let span = last.1 - before.1;
        let limit = s.track_height / 4.0 * window_height as f64 / 1440.0;
        let b = before.0.centre();
        let dx = clamp((centre.x - b.x) / span * ahead, -limit, limit);
        let dy = clamp((centre.y - b.y) / span * ahead, -limit, limit);
        Point2d::new(centre.x + dx, centre.y + dy)
    }

    /// MiningWorker.Process.
    #[allow(clippy::too_many_arguments)]
    fn process(
        &mut self,
        crop: &Image<u8>,
        region: Rect,
        width: i32,
        height: i32,
        frame_ms: f64,
        now_ms: f64,
        locked: MiningState,
    ) -> MiningEvent {
        let settings = self.reader.settings.clone();
        if self.state.is_none() || self.state_locked_ms != locked.locked_ms {
            self.forget_lock();
            self.state = Some(MiningLabelState::new(
                &settings,
                locked.locked_ms,
                locked.value,
                locked.label.clone(),
            ));
            self.colours = Some(LabelColours::new(
                &settings,
                locked.text_colour,
                locked.back_colour,
            ));
            self.state_locked_ms = locked.locked_ms;
            self.sent_digit_height = locked.digit_height;
            self.pose.reset();
            self.pose.add(&locked.corners, locked.locked_ms);
            self.place.reset();
            self.place.add(
                locked.corners.centre(),
                locked.locked_ms,
                height,
                self.sent_digit_height,
            );
        }
        self.fov.set_game_fov(self.game_fov_degrees, frame_ms);
        let read_due =
            frame_ms - self.last_read_ms >= settings.read_due_share * 1000.0 / settings.read_hz;
        let expected = self.expected(&locked, frame_ms, height);
        let read = self.reader.track(
            crop,
            region,
            height.max(0) as usize,
            read_due,
            Some(expected),
        );
        if read.read {
            self.last_read_ms = frame_ms;
        }
        let state = self.state.as_mut().expect("the label's state");
        let changed = state.apply(&read, frame_ms, &self.table);
        let ended = state.ended;
        let sure = !ended && read.state == SignalState::Signal;
        let colours = self.colours.as_mut().expect("the label's colours");
        let recoloured = sure && colours.add(read.text_colour, read.back_colour, now_ms);
        let mut moved = false;
        self.ink_centre = None;
        if read.found() && !ended {
            self.before = self.last;
            self.last = Some((read.corners, frame_ms));
            moved = self.follow(&read, crop, region, frame_ms, height);
        }
        if !(changed || recoloured || moved) {
            return MiningEvent::Tracked {
                read,
                changed: false,
            };
        }
        // MiningWorker.Publish
        let state = self.state.as_ref().expect("the label's state");
        if ended {
            self.locked = None;
            self.forget_lock();
            return MiningEvent::Ended(read);
        }
        let colours = self.colours.as_ref().expect("the label's colours");
        let mut next = MiningState {
            value: state.value,
            label: state.label.clone(),
            text_colour: colours.text,
            back_colour: colours.back,
            ..locked
        };
        if moved && self.pose.has_pose() {
            let corners = self
                .pose
                .corners(width, height, self.fov.shown(frame_ms), frame_ms);
            let place = if self.place.place.x.is_finite() {
                self.place.place
            } else {
                corners.centre()
            };
            next.corners = corners;
            next.signal_box = corners.bounds();
            next.digit_height = self.sent_digit_height;
            next.corners_ms = frame_ms;
            next.velocity_x = self.place.velocity.0;
            next.velocity_y = self.place.velocity.1;
            next.place_x = place.x;
            next.place_y = place.y;
        }
        self.locked = Some(next);
        MiningEvent::Tracked {
            read,
            changed: true,
        }
    }

    /// MiningWorker.Follow: the look's box, nudged onto its ink, into the
    /// pose and place filters.
    fn follow(
        &mut self,
        read: &SignalRead,
        crop: &Image<u8>,
        region: Rect,
        frame_ms: f64,
        height: i32,
    ) -> bool {
        let value = self.state.as_ref().and_then(|s| s.value);
        self.ink_centre = self.ink.refine(crop, region, &read.corners, value);
        let corners = match self.ink_centre {
            Some(c) => {
                let o = read.corners.centre();
                read.corners.offset(c.x - o.x, c.y - o.y)
            }
            None => read.corners,
        };
        self.pose.add(&corners, frame_ms);
        self.place
            .add(corners.centre(), frame_ms, height, self.sent_digit_height);
        if self.pose.held_height().is_finite() && !self.pose.size_settling() {
            self.sent_digit_height = self.pose.held_height() * CAP_SHARE;
        }
        true
    }

    fn forget_lock(&mut self) {
        self.state = None;
        self.colours = None;
        self.state_locked_ms = f64::NAN;
        self.last = None;
        self.before = None;
        self.last_read_ms = f64::NEG_INFINITY;
        self.pose.reset();
        self.place.reset();
        self.ink.reset();
        self.ink_centre = None;
    }
}
