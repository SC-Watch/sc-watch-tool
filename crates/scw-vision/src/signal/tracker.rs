//! The tracker: IRIS 2.4's ScanWorker.SearchMining (find the scanner's
//! signal in the search area and lock on when its number is read) and
//! MiningWorker (follow the locked signal in a window round where it should
//! be at most TrackMaxHz times a second, read it at most ReadHz times, keep
//! the label's value, colours and place, and freeze the label where it is
//! while the number is lost), fed one capture at a time.

use crate::image::{Image, Rect};

use super::boxread::CAP_SHARE;
use super::corners::{BoxCorners, Point2d};
use super::finder::MiningModels;
use super::ink::BoxInk;
use super::place::{LabelPlace, LabelStage};
use super::pose::{BoxPoseFilter, HudFov};
use super::reader::{
    Expected, MiningSearch, MiningSignalReader, SignalRead, SignalState, area_share, boundary_area,
    search_area, search_reads, to_window_rect, track_window,
};
use super::state::{LabelColours, LabelFreeze, MiningLabelState, MiningState};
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
    /// Nothing locked and no number read: the search.
    Searching(MiningSearch),
    /// A signal's number read and locked on: the search, and the label if
    /// the table names the number.
    Locked(MiningSearch, Option<String>),
    /// A tracked look; `changed` when the label's text, colours or place
    /// changed.
    Tracked { read: SignalRead, changed: bool },
    /// No number for the hold time: the lock is over.
    Ended(SignalRead),
    /// A frame not looked at: no newer than the last, or sooner than the
    /// tracking rate allows.
    Skipped,
}

/// TrackingSchedule: frames taken at most `cap_hz` times a second (a
/// little early allowed, and no catching up after a gap).
#[derive(Clone, Debug)]
pub struct TrackingSchedule {
    next_allowed: f64,
}

impl Default for TrackingSchedule {
    fn default() -> Self {
        Self {
            next_allowed: f64::NAN,
        }
    }
}

impl TrackingSchedule {
    pub fn reset(&mut self) {
        self.next_allowed = f64::NAN;
    }

    /// TrackingSchedule.Offer: whether a frame at `frame_ms` is taken (and
    /// if so, taken).
    pub fn offer(&mut self, frame_ms: f64, cap_hz: f64) -> bool {
        if !self.due(frame_ms, cap_hz) {
            return false;
        }
        self.take(frame_ms, cap_hz);
        true
    }

    /// TrackingSchedule.Due: whether a frame at `frame_ms` may be taken.
    pub fn due(&self, frame_ms: f64, cap_hz: f64) -> bool {
        self.next_allowed.is_nan() || frame_ms >= self.next_allowed - slack_ms(1000.0 / cap_hz)
    }

    /// TrackingSchedule.Take: a frame at `frame_ms` taken.
    pub fn take(&mut self, frame_ms: f64, cap_hz: f64) {
        let period = 1000.0 / cap_hz;
        self.next_allowed = if self.next_allowed.is_nan() {
            frame_ms + period
        } else {
            super::max(self.next_allowed + period, frame_ms - period)
        };
    }
}

/// PipelineSettings.SlackMs: how early a tick may come.
fn slack_ms(period_ms: f64) -> f64 {
    super::max(1.0, period_ms * 0.15)
}

/// What the last tracked look did beside its read (what IRIS's worker
/// writes to its trace).
#[derive(Clone, Debug, PartialEq)]
pub struct TrackLook {
    /// Where the ink put the box's centre (None: not looked for or not
    /// found).
    pub ink_centre: Option<Point2d>,
    /// The field of view the HUD is drawn with.
    pub fov: f64,
    pub moved: bool,
    pub frozen: bool,
    pub stopped: bool,
    pub stage: LabelStage,
    pub label: Option<String>,
    pub ended: bool,
}

pub struct MiningTracker {
    pub reader: MiningSignalReader,
    table: MiningTable,
    /// Where to search while nothing is locked: IRIS's tracking boundary,
    /// or the settings' search area when None.
    pub boundary: Option<MiningBoundary>,
    /// The game's vertical field of view (degrees; NaN until known).
    pub game_fov_degrees: f64,
    /// Locked looks a second at most (0: every frame), and reads.
    pub track_max_hz: f64,
    pub read_hz: f64,
    locked: Option<MiningState>,
    published: Option<MiningState>,
    state: Option<MiningLabelState>,
    colours: Option<LabelColours>,
    last: Option<(BoxCorners, f64)>,
    before: Option<(BoxCorners, f64)>,
    pose: BoxPoseFilter,
    place: LabelPlace,
    fov: HudFov,
    ink: BoxInk,
    freeze: LabelFreeze,
    schedule: TrackingSchedule,
    read_schedule: TrackingSchedule,
    /// The last tracked look's part beside its read.
    pub look: Option<TrackLook>,
    sent_digit_height: f64,
    state_locked_ms: f64,
    /// MiningWorker's last frame looked at.
    last_frame_ms: f64,
    /// The last frame fed, searched or tracked (NaN before the first).
    fed_ms: f64,
}

impl MiningTracker {
    pub fn new(settings: MiningSettings, models: &MiningModels, table: MiningTable) -> Self {
        Self {
            pose: BoxPoseFilter::new(&settings),
            place: LabelPlace::new(&settings),
            fov: HudFov::new(&settings),
            ink: BoxInk::new(&settings),
            freeze: LabelFreeze::new(&settings),
            track_max_hz: settings.track_normal_hz,
            read_hz: settings.read_normal_hz,
            reader: MiningSignalReader::new(settings, models.finder.clone(), models.reader.clone()),
            table,
            boundary: Some(MiningBoundary::default()),
            game_fov_degrees: f64::NAN,
            locked: None,
            published: None,
            state: None,
            colours: None,
            last: None,
            before: None,
            schedule: TrackingSchedule::default(),
            read_schedule: TrackingSchedule::default(),
            look: None,
            sent_digit_height: 0.0,
            state_locked_ms: f64::NAN,
            last_frame_ms: f64::NEG_INFINITY,
            fed_ms: f64::NAN,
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

    /// Forgets everything: nothing locked, nothing shown (MiningWorker's
    /// SyncEpoch).
    pub fn reset(&mut self) {
        self.locked = None;
        self.last_frame_ms = f64::NEG_INFINITY;
        self.schedule.reset();
        self.forget_lock();
        self.look = None;
    }

    /// The part of a `width` x `height` window to capture next: the search
    /// area while nothing is locked (ScanWorker.MiningSearchArea), else the
    /// track window round where the signal will be (MiningWorker.Prepare):
    /// `latest_frame_ms` is the newest frame's time and `interval_ms` the
    /// time to the next.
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
    /// colour changes and places a stopped label.
    ///
    /// Not in IRIS, which captures without a break: frames more than the
    /// hold time apart (the overlay paused) end the lock first, as the
    /// signal going would have.
    pub fn feed(
        &mut self,
        crop: &Image<u8>,
        region: Rect,
        width: i32,
        height: i32,
        frame_ms: f64,
        now_ms: f64,
    ) -> MiningEvent {
        let gap = frame_ms - self.fed_ms;
        if gap > self.reader.settings.hold_ms && self.locked.is_some() {
            self.reset();
        }
        self.fed_ms = frame_ms;
        match self.locked.clone() {
            None => self.search(crop, region, width, height, frame_ms),
            Some(locked) => self.process(crop, region, width, height, frame_ms, now_ms, locked),
        }
    }

    /// ScanWorker.SearchMining: as many symbols read as the area's share
    /// of the window allows, until one's number is the scanner's.
    fn search(
        &mut self,
        crop: &Image<u8>,
        region: Rect,
        width: i32,
        height: i32,
        frame_ms: f64,
    ) -> MiningEvent {
        let top = search_reads(area_share(region, width, height), &self.reader.settings);
        self.reader.game_fov_degrees = self.game_fov_degrees;
        let table = &self.table;
        let search = self.reader.search(crop, region, width, height, top, |r| {
            MiningLabelState::is_number(r, table)
        });
        if !search.read.found() || !search.locked {
            return MiningEvent::Searching(search);
        }
        let state = MiningState::from_lock(&search.read, frame_ms, &self.table);
        let label = state.label.clone();
        self.locked = Some(state);
        MiningEvent::Locked(search, label)
    }

    /// MiningWorker.Expected: where the signal should be in this frame -
    /// its last centre led on by its speed over the last two looks - and
    /// how far it may be from there.
    fn expected(&self, locked: &MiningState, frame_ms: f64, window_height: i32) -> Expected {
        let s = &self.reader.settings;
        let wh = window_height as f64;
        let reach = |digit: f64, since_ms: f64| {
            s.track_gate_lines * digit
                + s.track_gate_grow_px_per_ms * wh / 1440.0 * super::max(0.0, since_ms)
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
        let ahead = super::max(0.0, frame_ms - last.1);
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

    /// MiningWorker.Predict: where the signal will be in the next frame.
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
        let ahead = super::max(0.0, latest_frame_ms - last.1) + interval_ms;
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
        if frame_ms <= self.last_frame_ms {
            return MiningEvent::Skipped;
        }
        self.last_frame_ms = frame_ms;
        if self.track_max_hz > 0.0 && !self.schedule.offer(frame_ms, self.track_max_hz) {
            return MiningEvent::Skipped;
        }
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
            self.freeze.start(locked.locked_ms);
        }
        self.fov.set_game_fov(self.game_fov_degrees, frame_ms);
        self.reader.game_fov_degrees = self.game_fov_degrees;
        let read_due = self.read_hz > 0.0 && self.read_schedule.due(frame_ms, self.read_hz);
        let expected = self.expected(&locked, frame_ms, height);
        let read = self
            .reader
            .track(crop, region, width, height, read_due, Some(expected));
        if read.read {
            self.read_schedule.take(frame_ms, self.read_hz);
        }
        let state = self.state.as_mut().expect("the label's state");
        let changed = state.apply(&read, frame_ms, &self.table);
        let ended = state.ended;
        let last_number_ms = state.last_number_ms();
        let sure = !ended && read.state == SignalState::Signal;
        let colours = self.colours.as_mut().expect("the label's colours");
        let recoloured = sure && colours.add(read.text_colour, read.back_colour, now_ms);
        let number = MiningLabelState::is_number(&read, &self.table);
        let frozen = self
            .freeze
            .look(frame_ms, read.found(), number, last_number_ms);
        let mut moved = false;
        let mut stopped = false;
        let mut ink_centre = None;
        if read.found() && !frozen && !ended {
            self.before = self.last;
            self.last = Some((read.corners, frame_ms));
            ink_centre = self.follow(&read, crop, region, frame_ms, height);
            moved = true;
        } else if !ended
            && let Some(shown) = self.published.as_ref().filter(|p| p.placed())
            && (shown.velocity_x != 0.0 || shown.velocity_y != 0.0)
        {
            let (x, y) = shown.place_at(now_ms, &settings);
            self.place.stop(Point2d::new(x, y));
            stopped = true;
        }
        let state = self.state.as_ref().expect("the label's state");
        self.look = Some(TrackLook {
            ink_centre,
            fov: self.fov.shown(frame_ms),
            moved,
            frozen,
            stopped,
            stage: self.place.stage,
            label: state.label.clone(),
            ended,
        });
        if !(changed || recoloured || moved || stopped) {
            return MiningEvent::Tracked {
                read,
                changed: false,
            };
        }
        // MiningWorker.Publish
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
        } else if stopped && self.place.place.x.is_finite() {
            next.place_x = self.place.place.x;
            next.place_y = self.place.place.y;
            next.velocity_x = 0.0;
            next.velocity_y = 0.0;
            next.corners_ms = frame_ms;
        }
        self.published = Some(next.clone());
        self.locked = Some(next);
        MiningEvent::Tracked {
            read,
            changed: true,
        }
    }

    /// MiningWorker.Follow: the look's box, nudged onto its ink, into the
    /// pose and place filters; where the ink put its centre.
    fn follow(
        &mut self,
        read: &SignalRead,
        crop: &Image<u8>,
        region: Rect,
        frame_ms: f64,
        height: i32,
    ) -> Option<Point2d> {
        let value = self.state.as_ref().and_then(|s| s.value);
        let ink_centre = self.ink.refine(crop, region, &read.corners, value);
        let corners = match ink_centre {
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
        ink_centre
    }

    /// MiningWorker.ForgetLock.
    fn forget_lock(&mut self) {
        self.state = None;
        self.colours = None;
        self.state_locked_ms = f64::NAN;
        self.last = None;
        self.before = None;
        self.read_schedule.reset();
        self.published = None;
        self.pose.reset();
        self.place.reset();
        self.ink.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schedule_caps_the_rate() {
        let mut s = TrackingSchedule::default();
        assert!(s.offer(0.0, 40.0));
        // 25 ms a frame, 3.75 ms early allowed
        assert!(!s.offer(20.0, 40.0));
        assert!(s.offer(21.25, 40.0));
        assert!(!s.due(40.0, 40.0));
        assert!(s.due(46.25, 40.0));
        // after a gap, the schedule is at most a period behind: a frame or
        // two at once, then the rate again
        assert!(s.offer(500.0, 40.0));
        assert!(s.offer(505.0, 40.0));
        assert!(s.offer(506.0, 40.0));
        assert!(!s.offer(507.0, 40.0));
        assert!(s.offer(521.25, 40.0));
    }
}
