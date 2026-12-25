//! The parts on one belt, shared by every program.
//!
//! A table holds the parts a camera saw (or a program added by hand). Each part keeps a
//! number (its UID) for as long as it is on the belt. The belt carries it: where it is at
//! any moment follows from how far the belt has run since it was last seen. One program at
//! a time may hold it (a claim with a time limit), so two robots over the same belt never go
//! for the same part.
//!
//! Nothing here takes a picture, reads a clock or an encoder: the callers pass the moment
//! (device clock, seconds) and how far the belt has run (mm). The rules are those of Delta X
//! Software 2's tracking, with two differences:
//!
//! - A part that has ridden out of the camera's view is not "missing": it is no longer
//!   seen, and stays in the table until it leaves the belt. (The old app dropped it after
//!   five pictures, wherever it was.)
//! - On a table whose parts lie still, a part that was picked is taken out at once, so the
//!   next picture decides again what lies there.

use deltax_contract::FoundPart;

/// Pictures in a row a new part must be on before programs may take it.
pub(crate) const CONFIRM_AFTER: u32 = 2;
/// Pictures a confirmed part may be missing from, where the camera should see it.
pub(crate) const MISSES_CONFIRMED: u32 = 5;
/// The same for a part seen once only.
pub(crate) const MISSES_TENTATIVE: u32 = 1;
/// Pictures in a row that must say another kind before a part changes kind.
pub(crate) const KIND_CHANGE_AFTER: u32 = 3;
/// A sighting this close (mm) to a part already picked is that part, not a new one.
pub(crate) const SAME_PLACE_MM: f64 = 5.0;
/// A part is forgotten once the belt has carried it this far (mm) from where it was first
/// seen: it is long past every robot.
pub(crate) const RIDE_AT_MOST_MM: f64 = 3000.0;
/// The shortest time a claim lasts, s.
pub(crate) const SHORTEST_LEASE_S: f64 = 1.0;
/// A part this close (mm) to the edge of the picture may be cut by it: not counted missing.
const EDGE_MARGIN_MM: f64 = 2.0;
/// How long a robot stays with a part on a belt to take it or put it down (down, the
/// gripper, a dwell, up), s: a claim leaves out what would leave its reach meanwhile.
pub(crate) const PICK_S: f64 = 0.5;
/// What a move takes beyond its length over the feed (speeding up, slowing down, the
/// program's next lines), s.
pub(crate) const START_S: f64 = 0.15;
/// A robot's feed when the app does not know it, mm/s.
pub(crate) const USUAL_FEED: f64 = 300.0;

/// Which parts a program asks for, by what the checks of the vision job said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Which {
    /// Those that passed, or have nothing to check.
    #[default]
    Good,
    /// Those that failed a check: a robot that takes the rejects off.
    Failed,
    Any,
}

impl Which {
    fn takes(self, pass: Option<bool>) -> bool {
        match self {
            Which::Good => pass != Some(false),
            Which::Failed => pass == Some(false),
            Which::Any => true,
        }
    }
}

/// A part a robot holds or took off, that another job on the same belt knows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Taken {
    /// Where it is now, in the coordinates of the table that is asked.
    pub at: [f64; 2],
    /// Short and long side, mm (0: not known).
    pub width: f64,
    pub length: f64,
}

impl Taken {
    /// `track`, now at `p`, is this part: two parts do not lie on one place.
    fn is(&self, track: &Track, p: [f64; 2]) -> bool {
        let known = |v: f64| if v > 0.0 { v } else { f64::INFINITY };
        let side = known(self.width).min(known(track.width));
        let near = if side.is_finite() {
            SAME_PLACE_MM.max(0.5 * side)
        } else {
            SAME_PLACE_MM
        };
        let (a, b) = (self.length, track.length);
        let alike = a <= 0.0 || b <= 0.0 || (a - b).abs() < a.max(b) / 3.0;
        alike && (self.at[0] - p[0]).hypot(self.at[1] - p[1]) <= near
    }
}

/// One part on one picture, in the coordinates of the job's calibration (mm).
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Sighted {
    pub kind: u32,
    pub label: String,
    pub x: f64,
    pub y: f64,
    /// Short and long side, mm.
    pub width: f64,
    pub length: f64,
    /// Direction of the long side, degrees; `None` for a round part.
    pub angle: Option<f64>,
    pub directed: bool,
    /// 0–1.
    pub confidence: f64,
    /// Everything the picture said of it: its checks, kind, text, code.
    pub part: FoundPart,
}

/// From the table's coordinates (those of the robot of the camera's first calibration) to
/// another robot's: `[x', y'] = M · [x, y, 1]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plane(pub [[f64; 3]; 2]);

impl Plane {
    pub fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        let m = &self.0;
        [
            m[0][0] * p[0] + m[0][1] * p[1] + m[0][2],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2],
        ]
    }

    /// A direction or a velocity (no shift).
    pub fn turn(&self, v: [f64; 2]) -> [f64; 2] {
        let m = &self.0;
        [
            m[0][0] * v[0] + m[0][1] * v[1],
            m[1][0] * v[0] + m[1][1] * v[1],
        ]
    }

    /// How far the other robot's frame is turned from the table's, degrees.
    pub fn degrees(&self) -> f64 {
        let m = &self.0;
        // The mean of where X and Y go: a plain turn when the two frames are alike.
        (m[1][0] - m[0][1]).atan2(m[0][0] + m[1][1]).to_degrees()
    }
}

/// A rectangle programs give: X from..to, Y from..to (mm), in the coordinates of the robot
/// that asks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub x: [f64; 2],
    pub y: [f64; 2],
    /// The asking robot's frame, when it is not the table's.
    pub to_robot: Option<Plane>,
    /// The asking robot, when the app knows where it is and how far it reaches: a part that
    /// will have left its reach by the time it gets there is not in the area.
    pub reach: Option<Reach>,
    /// Good parts, rejects, or both.
    pub which: Which,
}

/// Where a robot is, how fast it goes and how far it reaches, in its own coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reach {
    /// Where its tool is (X, Y), mm.
    pub tool: [f64; 2],
    /// How fast it moves, mm/s.
    pub feed: f64,
    /// The radius of its reach around its base (0, 0), mm.
    pub radius: f64,
    /// The belt's velocity in its coordinates, mm/s.
    pub velocity: [f64; 2],
}

impl Reach {
    /// The robot can still get to a part that is at `p` now and stay with it for
    /// [`PICK_S`] inside its reach.
    pub fn keeps(&self, p: [f64; 2]) -> bool {
        let feed = if self.feed.is_finite() && self.feed > 1.0 {
            self.feed
        } else {
            USUAL_FEED
        };
        let at = |t: f64| [p[0] + self.velocity[0] * t, p[1] + self.velocity[1] * t];
        // The part moves while the robot flies to it: a few rounds find where they meet.
        let mut t = 0.0;
        for _ in 0..4 {
            let q = at(t);
            t = START_S + (q[0] - self.tool[0]).hypot(q[1] - self.tool[1]) / feed;
        }
        let inside = |q: [f64; 2]| q[0].hypot(q[1]) <= self.radius;
        inside(at(t)) && inside(at(t + PICK_S))
    }
}

impl Area {
    pub fn everywhere() -> Self {
        Self {
            x: [f64::NEG_INFINITY, f64::INFINITY],
            y: [f64::NEG_INFINITY, f64::INFINITY],
            to_robot: None,
            reach: None,
            which: Which::Good,
        }
    }

    #[cfg(test)]
    pub fn holds_for_test(&self, p: [f64; 2]) -> bool {
        self.holds(p)
    }

    /// `p` in the table's coordinates.
    fn holds(&self, p: [f64; 2]) -> bool {
        let p = self.to_robot.map_or(p, |plane| plane.apply(p));
        let within =
            |v: f64, range: [f64; 2]| v >= range[0].min(range[1]) && v <= range[0].max(range[1]);
        within(p[0], self.x) && within(p[1], self.y) && self.reach.is_none_or(|r| r.keeps(p))
    }
}

/// What one picture covers: the four corners of the area looked at, in order around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View(pub [[f64; 2]; 4]);

impl View {
    /// `p` is inside, at least `margin` mm from every side.
    pub fn holds(&self, p: [f64; 2], margin: f64) -> bool {
        let mut sign = 0.0f64;
        for i in 0..4 {
            let (a, b) = (self.0[i], self.0[(i + 1) % 4]);
            let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
            let length = ex.hypot(ey);
            if length < 1e-9 {
                return false;
            }
            // Distance to this side, positive on one hand of it.
            let d = (ex * (p[1] - a[1]) - ey * (p[0] - a[0])) / length;
            if d.abs() < margin {
                return false;
            }
            if sign == 0.0 {
                sign = d.signum();
            } else if d.signum() != sign {
                return false;
            }
        }
        true
    }
}

/// One part the table knows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Track {
    pub uid: u64,
    pub kind: u32,
    pub label: String,
    pub confidence: f64,
    /// Where it lay (X, Y, Z in mm) when the belt had run `travel` mm.
    at: [f64; 3],
    travel: f64,
    /// The belt's run when it came into the table.
    born: f64,
    pub width: f64,
    pub length: f64,
    pub angle: f64,
    pub angle_known: bool,
    pub directed: bool,
    pub hits: u32,
    pub misses: u32,
    pub confirmed: bool,
    pub picked: bool,
    /// Picked and no longer shown to programs (`removeObject`).
    hidden: bool,
    pub owner: Option<String>,
    /// When the claim runs out, device clock, s.
    pub lease_until: f64,
    /// Added to its position and angle for whoever holds it (`setObjectOffset`).
    offset: [f64; 3],
    angle_offset: f64,
    /// Another kind the last pictures said, and how many in a row.
    candidate: Option<(u32, u32)>,
    /// When a picture last showed it, device clock, s.
    pub seen_at: f64,
    /// The carton it is a place of (`addCarton`).
    pub carton: Option<u64>,
    /// What the pictures said of it. A held part keeps what it was claimed with.
    pub part: FoundPart,
    /// Pictures in a row that it did not fail a check on.
    passed: u32,
}

impl Track {
    /// `TENTATIVE` → `CONFIRMED` → `CLAIMED` → `PICKED`; `LOST` while a picture misses it.
    pub fn state(&self) -> &'static str {
        if self.picked {
            "PICKED"
        } else if self.owner.is_some() {
            "CLAIMED"
        } else if self.misses > 0 {
            "LOST"
        } else if self.confirmed {
            "CONFIRMED"
        } else {
            "TENTATIVE"
        }
    }

    /// The angle programs get, with the holder's offset.
    pub fn pick_angle(&self) -> f64 {
        self.angle + self.angle_offset
    }
}

/// The parts of one belt (or of one list made by hand).
#[derive(Clone, Debug)]
pub(crate) struct Table {
    tracks: Vec<Track>,
    next_uid: u64,
    /// Unit vector along the belt; zero when the parts lie still.
    direction: [f64; 2],
    /// The last picture taken in.
    pub frame_id: u64,
    /// Pictures taken in so far.
    pub frames: u64,
    /// Pictures left out because the encoder did not say where the belt was when they were
    /// taken (its reports came late: the computer was held up for a moment).
    pub skipped: u64,
    /// When the last picture was taken in, device clock, s.
    pub pictured_at: Option<f64>,
    /// From that picture being taken to its parts being in the table, ms.
    pub latency_ms: f64,
    /// A program put parts in by hand (`addObject`).
    pub by_hand: bool,
    /// Why the last picture could not be used; empty when it could.
    pub fault: String,
    /// The cartons with places still to fill, oldest first.
    cartons: Vec<Carton>,
    next_carton: u64,
    /// What became of the cartons so far.
    pub carton_count: CartonCount,
    /// What robots hold or took off this belt through another job, now: those parts are not
    /// handed out again. Set by the caller before each question.
    pub elsewhere: Vec<Taken>,
}

/// A carton on a belt: places put on the list together (`addCarton`).
#[derive(Clone, Debug, PartialEq)]
struct Carton {
    id: u64,
    /// Its places' UIDs.
    places: Vec<u64>,
    /// Places a robot filled (`completeObject`).
    filled: usize,
}

/// How a carton ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CartonEnd {
    /// Every place filled.
    Full,
    /// Gone out of every robot's reach with places still empty.
    Short,
}

/// What became of the cartons of a table.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct CartonCount {
    /// Cartons put on the list.
    pub seen: u64,
    pub full: u64,
    pub short: u64,
    /// The last that ended: its number, how, its places and how many stayed empty.
    pub last: Option<(u64, CartonEnd, usize, usize)>,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            next_uid: 1,
            direction: [0.0; 2],
            frame_id: 0,
            frames: 0,
            skipped: 0,
            pictured_at: None,
            latency_ms: 0.0,
            by_hand: false,
            fault: String::new(),
            cartons: Vec::new(),
            next_carton: 1,
            carton_count: CartonCount::default(),
            elsewhere: Vec::new(),
        }
    }
}

impl Table {
    /// The belt runs along `direction` (any length; zero: the parts lie still).
    pub fn set_direction(&mut self, direction: [f64; 2]) {
        let length = direction[0].hypot(direction[1]);
        self.direction = if length.is_finite() && length > 1e-9 {
            [direction[0] / length, direction[1] / length]
        } else {
            [0.0; 2]
        };
    }

    pub fn direction(&self) -> [f64; 2] {
        self.direction
    }

    fn moving(&self) -> bool {
        self.direction != [0.0; 2]
    }

    /// Forget every part and every picture (the belt it described is another one now).
    pub fn reset(&mut self) {
        let (next_uid, next_carton) = (self.next_uid, self.next_carton);
        *self = Self {
            next_uid,
            next_carton,
            direction: self.direction,
            ..Self::default()
        };
    }

    /// Every part in the table, picked and hidden ones too, oldest first.
    pub fn all(&self) -> impl Iterator<Item = &Track> {
        self.tracks.iter()
    }

    /// The parts programs see, oldest first.
    pub fn visible(&self) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(|t| !t.hidden)
    }

    #[cfg(test)]
    fn find(&self, uid: u64) -> Option<&Track> {
        self.tracks.iter().find(|t| t.uid == uid)
    }

    /// Where `track` is once the belt has run `travel` mm (without the holder's offset).
    fn position(&self, track: &Track, travel: f64) -> [f64; 2] {
        let ride = travel - track.travel;
        [
            track.at[0] + self.direction[0] * ride,
            track.at[1] + self.direction[1] * ride,
        ]
    }

    /// Where a robot should go for `track` once the belt has run `travel` mm: X, Y, Z with
    /// the holder's offset. `None` for `travel` gives where it was last seen.
    pub fn pick_point(&self, track: &Track, travel: Option<f64>) -> [f64; 3] {
        let [x, y] = self.position(track, travel.unwrap_or(track.travel));
        [
            x + track.offset[0],
            y + track.offset[1],
            track.at[2] + track.offset[2],
        ]
    }

    /// Claims whose time is up are given back.
    pub fn expire(&mut self, now: f64) {
        for track in &mut self.tracks {
            if track.owner.is_some() && track.lease_until <= now {
                track.owner = None;
            }
        }
    }

    /// How well a sighting fits a part, the smaller the better; `None` when it cannot be it.
    fn cost(&self, seen: &Sighted, track: &Track, travel: f64) -> Option<f64> {
        let [x, y] = self.position(track, travel);
        let distance = (x - seen.x).hypot(y - seen.y);
        let size = seen.width.min(seen.length);
        let gate = (0.5 * if size > 0.0 { size } else { 10.0 }).max(3.0);
        if distance > gate {
            return None;
        }
        let same = seen.kind == track.kind;
        // Another kind must sit right on it; a part someone holds keeps its kind anyway.
        if !same && track.owner.is_none() && distance > 0.6 * gate {
            return None;
        }
        let scale = track.width.max(track.length).max(1.0);
        let size_off =
            ((seen.width - track.width).abs() + (seen.length - track.length).abs()) / scale;
        Some(distance + size_off + if same { 0.0 } else { 0.4 * gate })
    }

    /// Take in one picture: `seen` are its parts, `travel` how far the belt had run when it
    /// was taken, `view` the area it covers (`None`: everything).
    pub fn observe(&mut self, seen: &[Sighted], travel: f64, now: f64, view: Option<&View>) {
        self.expire(now);
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for (i, sighting) in seen.iter().enumerate() {
            for (j, track) in self.tracks.iter().enumerate() {
                if let Some(cost) = self.cost(sighting, track, travel) {
                    pairs.push((cost, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut track_of: Vec<Option<usize>> = vec![None; seen.len()];
        let mut matched = vec![false; self.tracks.len()];
        for (_, i, j) in pairs {
            if track_of[i].is_none() && !matched[j] {
                track_of[i] = Some(j);
                matched[j] = true;
            }
        }

        for (sighting, index) in seen.iter().zip(&track_of) {
            let Some(index) = *index else { continue };
            let track = &mut self.tracks[index];
            let z = sighting.part.z.unwrap_or(track.at[2]);
            track.at = [sighting.x, sighting.y, z];
            track.travel = travel;
            (track.width, track.length) = (sighting.width, sighting.length);
            track.confidence = sighting.confidence;
            track.directed = sighting.directed && sighting.angle.is_some();
            if let Some(angle) = sighting.angle {
                (track.angle, track.angle_known) = (angle, true);
            }
            track.hits += 1;
            track.misses = 0;
            track.seen_at = now;
            track.confirmed |= track.hits >= CONFIRM_AFTER;
            if sighting.kind == track.kind {
                track.label = sighting.label.clone();
                track.candidate = None;
            } else if track.owner.is_none() {
                let count = match track.candidate {
                    Some((kind, count)) if kind == sighting.kind => count + 1,
                    _ => 1,
                };
                if count >= KIND_CHANGE_AFTER {
                    track.kind = sighting.kind;
                    track.label = sighting.label.clone();
                    track.candidate = None;
                } else {
                    track.candidate = Some((sighting.kind, count));
                }
            }
            // One picture is enough to fail a part; a part that failed is good again after
            // several in a row say so (a shadow, a reflection).
            if track.owner.is_none() {
                let failed = sighting.part.pass == Some(false);
                track.passed = if failed { 0 } else { track.passed + 1 };
                let good_again =
                    track.part.pass != Some(false) || track.passed >= KIND_CHANGE_AFTER;
                if failed || (sighting.kind == track.kind && good_again) {
                    track.part = sighting.part.clone();
                }
            }
        }

        // A part the picture should show and does not is missing; one that rode out of the
        // picture is only out of sight. A part seen once that left the picture can never be
        // confirmed: it is let go.
        let mut gone = vec![false; self.tracks.len()];
        for index in 0..self.tracks.len() {
            if matched[index] || self.tracks[index].picked {
                continue;
            }
            let track = &self.tracks[index];
            let margin = 0.5 * track.width.max(track.length) + EDGE_MARGIN_MM;
            let in_sight = view.is_none_or(|v| v.holds(self.position(track, travel), margin));
            let track = &mut self.tracks[index];
            if in_sight {
                track.misses += 1;
                if !track.confirmed {
                    track.hits = 0;
                }
            } else if !track.confirmed && track.owner.is_none() {
                gone[index] = true;
            }
        }

        let mut fresh = Vec::new();
        for (sighting, index) in seen.iter().zip(&track_of) {
            if index.is_some() {
                continue;
            }
            let picked_already = self.tracks.iter().any(|track| {
                let [x, y] = self.position(track, travel);
                track.picked && (x - sighting.x).hypot(y - sighting.y) <= SAME_PLACE_MM
            });
            if picked_already {
                continue;
            }
            let z = sighting.part.z.unwrap_or(0.0);
            fresh.push(self.new_track(sighting, z, travel, now, 1));
        }

        let mut index = 0;
        self.tracks.retain(|track| {
            let keep = !gone[index]
                && (track.picked
                    || track.owner.is_some()
                    || track.misses
                        <= if track.confirmed {
                            MISSES_CONFIRMED
                        } else {
                            MISSES_TENTATIVE
                        });
            index += 1;
            keep
        });
        self.tracks.extend(fresh);
        self.leave(travel);
    }

    fn new_track(&mut self, seen: &Sighted, z: f64, travel: f64, now: f64, hits: u32) -> Track {
        let uid = self.next_uid;
        self.next_uid += 1;
        Track {
            uid,
            kind: seen.kind,
            label: seen.label.clone(),
            confidence: seen.confidence,
            at: [seen.x, seen.y, z],
            travel,
            born: travel,
            width: seen.width,
            length: seen.length,
            angle: seen.angle.unwrap_or(0.0),
            angle_known: seen.angle.is_some(),
            directed: seen.directed && seen.angle.is_some(),
            hits,
            misses: 0,
            confirmed: hits >= CONFIRM_AFTER,
            picked: false,
            hidden: false,
            owner: None,
            lease_until: 0.0,
            offset: [0.0; 3],
            angle_offset: 0.0,
            candidate: None,
            seen_at: now,
            carton: None,
            part: seen.part.clone(),
            passed: u32::from(seen.part.pass != Some(false)),
        }
    }

    /// Parts the belt has carried far past every robot are forgotten.
    pub fn leave(&mut self, travel: f64) {
        self.tracks
            .retain(|track| (travel - track.born).abs() <= RIDE_AT_MOST_MM);
    }

    /// Put a part in by hand: it counts as confirmed. Returns its UID.
    pub fn add(&mut self, part: &Sighted, z: f64, travel: f64, now: f64) -> u64 {
        let track = self.new_track(part, z, travel, now, CONFIRM_AFTER);
        let uid = track.uid;
        self.tracks.push(track);
        self.by_hand = true;
        uid
    }

    /// Put a carton's places in by hand, where they were when the belt had run `travel`:
    /// they count as confirmed and belong together. Returns the carton's number.
    pub fn add_carton(&mut self, places: &[(Sighted, f64)], travel: f64, now: f64) -> u64 {
        let id = self.next_carton;
        self.next_carton += 1;
        let mut uids = Vec::with_capacity(places.len());
        for (place, z) in places {
            let mut track = self.new_track(place, *z, travel, now, CONFIRM_AFTER);
            track.carton = Some(id);
            uids.push(track.uid);
            self.tracks.push(track);
        }
        self.by_hand = true;
        self.cartons.push(Carton {
            id,
            places: uids,
            filled: 0,
        });
        self.carton_count.seen += 1;
        id
    }

    /// End the cartons that are full, and those whose empty places have all gone out of
    /// reach: `gone` says it of a place at a point (the table's coordinates) once the belt
    /// has run `travel`. A place a robot holds is not given up on yet.
    pub fn settle_cartons(&mut self, travel: f64, gone: &dyn Fn([f64; 2]) -> bool) {
        let mut ended = Vec::new();
        for (n, carton) in self.cartons.iter().enumerate() {
            if carton.filled >= carton.places.len() {
                ended.push((n, CartonEnd::Full, 0));
                continue;
            }
            // A place taken out of the list (ridden past every robot) is gone; one filled
            // on a still table was taken out too, and is counted in `filled`.
            let open = carton.places.iter().any(|uid| {
                self.tracks.iter().any(|t| {
                    t.uid == *uid
                        && !t.picked
                        && (t.owner.is_some() || !self.moving() || !gone(self.position(t, travel)))
                })
            });
            if !open {
                ended.push((n, CartonEnd::Short, carton.places.len() - carton.filled));
            }
        }
        for (n, end, empty) in ended.into_iter().rev() {
            let carton = self.cartons.remove(n);
            match end {
                CartonEnd::Full => self.carton_count.full += 1,
                CartonEnd::Short => self.carton_count.short += 1,
            }
            // Ended in the order they came; the newest number is the last.
            if self.carton_count.last.is_none_or(|(id, ..)| id < carton.id) {
                self.carton_count.last = Some((carton.id, end, carton.places.len(), empty));
            }
        }
    }

    /// Cartons with places still to fill.
    pub fn open_cartons(&self) -> usize {
        self.cartons.len()
    }

    /// The parts robots hold or took off, where the belt has them now: what another job that
    /// sees the same belt must not hand out. Never the places of a carton.
    pub fn taken(&self, travel: f64, now: f64) -> Vec<Taken> {
        self.tracks
            .iter()
            .filter(|t| t.carton.is_none())
            .filter(|t| t.picked || (t.owner.is_some() && t.lease_until > now))
            .map(|t| Taken {
                at: self.position(t, travel),
                width: t.width,
                length: t.length,
            })
            .collect()
    }

    /// A robot holds or took this part through another job.
    pub fn taken_elsewhere(&self, track: &Track, travel: f64) -> bool {
        let p = self.position(track, travel);
        track.owner.is_none()
            && track.carton.is_none()
            && self.elsewhere.iter().any(|taken| taken.is(track, p))
    }

    fn eligible(&self, track: &Track, area: &Area, kind: Option<u32>, travel: f64) -> bool {
        let [x, y, _] = self.pick_point(track, Some(travel));
        track.confirmed
            && !track.picked
            && area.holds([x, y])
            && area.which.takes(track.part.pass)
            && !self.taken_elsewhere(track, travel)
            && kind.is_none_or(|k| track.kind == k)
    }

    /// Give `owner` one part inside `area`: the one furthest along the belt that nobody
    /// holds. Asking again renews the claim it has; an owner holds one part at a time.
    pub fn claim(
        &mut self,
        owner: &str,
        area: &Area,
        kind: Option<u32>,
        lease_s: f64,
        travel: f64,
        now: f64,
    ) -> Option<Track> {
        self.expire(now);
        let owner = owner.trim();
        if owner.is_empty() {
            return None;
        }
        let until = now + lease_s.max(SHORTEST_LEASE_S);
        let mine = |track: &Track| track.owner.as_deref() == Some(owner);
        if self.tracks.iter().any(mine) {
            let index = (0..self.tracks.len()).find(|&i| {
                mine(&self.tracks[i]) && self.eligible(&self.tracks[i], area, kind, travel)
            })?;
            self.tracks[index].lease_until = until;
            return Some(self.tracks[index].clone());
        }
        let along = if self.moving() {
            self.direction
        } else {
            [1.0, 0.0]
        };
        let progress = |track: &Track| {
            let [x, y] = self.position(track, travel);
            x * along[0] + y * along[1]
        };
        let index = (0..self.tracks.len())
            .filter(|&i| {
                self.tracks[i].owner.is_none() && self.eligible(&self.tracks[i], area, kind, travel)
            })
            .max_by(|&a, &b| progress(&self.tracks[a]).total_cmp(&progress(&self.tracks[b])))?;
        let track = &mut self.tracks[index];
        track.owner = Some(owner.to_string());
        track.lease_until = until;
        Some(track.clone())
    }

    fn held_by(&mut self, uid: u64, owner: &str, now: f64) -> Option<usize> {
        self.expire(now);
        let owner = owner.trim();
        if owner.is_empty() {
            return None;
        }
        self.tracks
            .iter()
            .position(|t| t.uid == uid && !t.picked && t.owner.as_deref() == Some(owner))
    }

    /// Give a part back. `false` when `owner` does not hold it.
    pub fn release(&mut self, uid: u64, owner: &str, now: f64) -> bool {
        let Some(index) = self.held_by(uid, owner, now) else {
            return false;
        };
        self.tracks[index].owner = None;
        true
    }

    /// The part was picked. On a belt it stays in the table as picked (`hide`: out of the
    /// programs' sight) and rides on, so a later picture does not take it for a new part;
    /// where parts lie still it is taken out. `false` when `owner` does not hold it.
    pub fn complete(&mut self, uid: u64, owner: &str, hide: bool, now: f64) -> bool {
        let Some(index) = self.held_by(uid, owner, now) else {
            return false;
        };
        if let Some(id) = self.tracks[index].carton {
            if let Some(carton) = self.cartons.iter_mut().find(|c| c.id == id) {
                carton.filled += 1;
            }
        }
        if self.moving() {
            let track = &mut self.tracks[index];
            track.picked = true;
            track.hidden = hide;
            track.owner = None;
        } else {
            self.tracks.remove(index);
        }
        true
    }

    /// Shift where the holder picks a part. `false` when `owner` does not hold it.
    pub fn set_offset(
        &mut self,
        uid: u64,
        owner: &str,
        offset: [f64; 3],
        angle: f64,
        now: f64,
    ) -> bool {
        if !(offset.iter().all(|v| v.is_finite()) && angle.is_finite()) {
            return false;
        }
        let Some(index) = self.held_by(uid, owner, now) else {
            return false;
        };
        self.tracks[index].offset = offset;
        self.tracks[index].angle_offset = angle % 180.0;
        true
    }

    /// The parts inside `area` a program could claim now, oldest first.
    pub fn in_area(&mut self, area: &Area, kind: Option<u32>, travel: f64, now: f64) -> Vec<Track> {
        self.expire(now);
        self.tracks
            .iter()
            .filter(|t| t.owner.is_none() && self.eligible(t, area, kind, travel))
            .cloned()
            .collect()
    }

    /// Take out the `index`-th part programs see. `false` when there is none.
    pub fn delete(&mut self, index: usize) -> bool {
        let Some(uid) = self.visible().nth(index).map(|t| t.uid) else {
            return false;
        };
        self.tracks.retain(|t| t.uid != uid);
        true
    }

    /// Take out every part.
    pub fn clear(&mut self) {
        self.tracks.clear();
        self.cartons.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc(kind: u32, x: f64, y: f64) -> Sighted {
        Sighted {
            kind,
            label: format!("kind {kind}"),
            x,
            y,
            width: 20.0,
            length: 20.0,
            angle: None,
            directed: false,
            confidence: 0.9,
            part: FoundPart::default(),
        }
    }

    /// A belt along +X, seen by a camera over X −100…100, Y −60…60.
    fn belt() -> (Table, View) {
        let mut table = Table::default();
        table.set_direction([30.0, 0.0]);
        let view = View([
            [-100.0, -60.0],
            [100.0, -60.0],
            [100.0, 60.0],
            [-100.0, 60.0],
        ]);
        (table, view)
    }

    fn uids(table: &Table) -> Vec<u64> {
        table.visible().map(|t| t.uid).collect()
    }

    const ALL: Area = Area {
        x: [-1000.0, 1000.0],
        y: [-1000.0, 1000.0],
        to_robot: None,
        reach: None,
        which: Which::Good,
    };

    #[test]
    fn a_part_keeps_its_number_while_the_belt_carries_it() {
        let (mut table, view) = belt();
        table.observe(&[disc(1, -80.0, 0.0)], 0.0, 0.0, Some(&view));
        assert_eq!(uids(&table), [1]);
        let first = table.find(1).unwrap().clone();
        assert_eq!((first.state(), first.confirmed), ("TENTATIVE", false));
        // Not before the second picture may anyone take it.
        assert!(table.claim("a", &ALL, None, 30.0, 0.0, 0.0).is_none());

        // 30 mm on: the same part (a little off), and a new one behind it.
        table.observe(
            &[disc(1, -50.4, 0.3), disc(1, -85.0, 20.0)],
            30.0,
            1.0,
            Some(&view),
        );
        assert_eq!(uids(&table), [1, 2]);
        let first = table.find(1).unwrap();
        assert_eq!((first.state(), first.hits), ("CONFIRMED", 2));
        assert_eq!(table.find(2).unwrap().state(), "TENTATIVE");
        // Between pictures it rides with the belt.
        let [x, y, _] = table.pick_point(first, Some(45.0));
        assert!((x + 35.4).abs() < 1e-9 && (y - 0.3).abs() < 1e-9, "{x} {y}");
    }

    #[test]
    fn out_of_the_picture_is_not_missing() {
        let (mut table, view) = belt();
        for travel in [0.0, 30.0] {
            table.observe(
                &[disc(1, 60.0 + travel, 0.0)],
                travel,
                travel / 30.0,
                Some(&view),
            );
        }
        // It rides out of the picture: twenty pictures without it, and it is still there.
        for step in 2..22 {
            table.observe(&[], 30.0 * step as f64, step as f64, Some(&view));
        }
        let track = table.find(1).expect("still on the belt");
        assert_eq!((track.state(), track.misses), ("CONFIRMED", 0));
        let [x, ..] = table.pick_point(track, Some(600.0));
        assert!((x - 660.0).abs() < 1e-9);
        // Far down the belt it is forgotten.
        table.observe(&[], RIDE_AT_MOST_MM + 1.0, 200.0, Some(&view));
        assert!(table.find(1).is_none());
    }

    #[test]
    fn a_part_the_picture_should_show_is_missing_then_forgotten() {
        let (mut table, view) = belt();
        // The belt stands: the part stays under the camera.
        table.observe(&[disc(1, 0.0, 0.0)], 0.0, 0.0, Some(&view));
        table.observe(&[disc(1, 0.0, 0.0)], 0.0, 0.1, Some(&view));
        for picture in 1..=MISSES_CONFIRMED {
            table.observe(&[], 0.0, 0.1 + picture as f64 * 0.1, Some(&view));
            let track = table.find(1).expect("kept for a few pictures");
            assert_eq!((track.state(), track.misses), ("LOST", picture));
        }
        // Seen again in time, it is the same part.
        table.observe(&[disc(1, 0.2, 0.0)], 0.0, 1.0, Some(&view));
        assert_eq!(table.find(1).unwrap().state(), "CONFIRMED");
        for picture in 0..=MISSES_CONFIRMED {
            table.observe(&[], 0.0, 2.0 + picture as f64 * 0.1, Some(&view));
        }
        assert!(table.find(1).is_none());

        // A part seen once is let go sooner, and at once when it leaves the picture.
        table.observe(&[disc(1, 0.0, 0.0)], 0.0, 5.0, Some(&view));
        table.observe(&[], 0.0, 5.1, Some(&view));
        assert_eq!(uids(&table).len(), 1);
        table.observe(&[], 0.0, 5.2, Some(&view));
        assert!(uids(&table).is_empty());
        table.observe(&[disc(1, 95.0, 0.0)], 0.0, 6.0, None);
        table.observe(&[], 30.0, 7.0, Some(&view));
        assert!(uids(&table).is_empty());
    }

    #[test]
    fn two_owners_never_get_the_same_part() {
        let (mut table, view) = belt();
        let parts = [
            disc(1, -40.0, 0.0),
            disc(2, 10.0, 20.0),
            disc(1, 50.0, -20.0),
        ];
        table.observe(&parts, 0.0, 0.0, Some(&view));
        table.observe(&parts, 0.0, 0.1, Some(&view));
        // The one furthest along the belt first.
        let a = table
            .claim("a", &ALL, None, 30.0, 0.0, 0.2)
            .expect("a part for a");
        assert_eq!((a.uid, a.state()), (3, "CLAIMED"));
        let b = table
            .claim("b", &ALL, None, 30.0, 0.0, 0.2)
            .expect("a part for b");
        assert_eq!(b.uid, 2);
        // Asking again gives the same part, with more time; never a second one.
        let again = table.claim("a", &ALL, None, 60.0, 0.0, 1.0).unwrap();
        assert_eq!((again.uid, again.lease_until), (3, 61.0));
        // Only the kind asked for, only inside the area.
        let c = table.claim("c", &ALL, Some(2), 30.0, 0.0, 1.0);
        assert!(c.is_none(), "the only part of kind 2 is b's");
        let narrow = Area {
            x: [0.0, 100.0],
            y: [-60.0, 60.0],
            to_robot: None,
            reach: None,
            which: Which::Good,
        };
        assert!(table.claim("c", &narrow, Some(1), 30.0, 0.0, 1.0).is_none());
        // The belt carries part 1 into the area: now it is c's.
        assert_eq!(
            table
                .claim("c", &narrow, Some(1), 30.0, 45.0, 2.0)
                .unwrap()
                .uid,
            1
        );
        // An owner that holds a part outside the area asked for gets nothing.
        assert!(table.claim("c", &ALL, Some(2), 30.0, 45.0, 2.0).is_none());
        assert!(table.in_area(&ALL, None, 45.0, 2.0).is_empty());
    }

    #[test]
    fn a_claim_runs_out_and_can_be_given_back() {
        let (mut table, view) = belt();
        for now in [0.0, 0.1] {
            table.observe(&[disc(1, 0.0, 0.0)], 0.0, now, Some(&view));
        }
        // A lease is never shorter than a second.
        let held = table.claim("a", &ALL, None, 0.01, 0.0, 1.0).unwrap();
        assert_eq!(held.lease_until, 1.0 + SHORTEST_LEASE_S);
        assert!(table.claim("b", &ALL, None, 30.0, 0.0, 1.5).is_none());
        // Time is up: b takes it, and a can no longer finish it.
        assert_eq!(table.claim("b", &ALL, None, 30.0, 0.0, 2.5).unwrap().uid, 1);
        assert!(!table.complete(1, "a", false, 2.6));
        assert!(!table.release(1, "a", 2.6));
        assert!(!table.set_offset(1, "a", [1.0, 0.0, 0.0], 0.0, 2.6));
        // b gives it back; a takes it and shifts where it picks.
        assert!(table.release(1, "b", 3.0));
        assert_eq!(table.find(1).unwrap().state(), "CONFIRMED");
        table.claim("a", &ALL, None, 30.0, 0.0, 3.1).unwrap();
        assert!(table.set_offset(1, "a", [2.0, -1.0, -5.0], 185.0, 3.2));
        let track = table.find(1).unwrap();
        assert_eq!(table.pick_point(track, Some(10.0)), [12.0, -1.0, -5.0]);
        assert_eq!(track.pick_angle(), 5.0);
    }

    #[test]
    fn a_picked_part_rides_on_and_is_not_found_again() {
        let (mut table, view) = belt();
        for travel in [0.0, 3.0] {
            table.observe(&[disc(1, travel, 0.0)], travel, travel, Some(&view));
        }
        table.claim("a", &ALL, None, 30.0, 3.0, 3.0).unwrap();
        assert!(table.complete(1, "a", false, 3.5));
        assert_eq!(table.find(1).unwrap().state(), "PICKED");
        assert!(table.claim("b", &ALL, None, 30.0, 3.0, 4.0).is_none());
        // The pick failed and the part still lies there: the camera sees it, and it is the
        // picked part, not a new one. Unseen, it stays as well.
        table.observe(&[disc(1, 6.0, 0.0)], 6.0, 6.0, Some(&view));
        table.observe(&[disc(1, 30.0, 4.0)], 26.0, 26.0, Some(&view));
        for travel in [30.0, 33.0, 36.0, 39.0, 42.0, 45.0, 48.0] {
            table.observe(&[], travel, travel, Some(&view));
        }
        assert_eq!(uids(&table), [1]);
        assert!(table.claim("b", &ALL, None, 30.0, 48.0, 48.0).is_none());

        // removeObject: picked and out of sight.
        table.observe(&[disc(2, -50.0, 30.0)], 48.0, 48.0, Some(&view));
        table.observe(&[disc(2, -47.0, 30.0)], 51.0, 51.0, Some(&view));
        let second = table.claim("b", &ALL, None, 30.0, 51.0, 51.0).unwrap();
        assert!(table.complete(second.uid, "b", true, 51.5));
        assert_eq!(uids(&table), [1]);
    }

    #[test]
    fn where_parts_lie_still_a_picked_part_is_taken_out() {
        let mut table = Table::default();
        let uid = table.add(&disc(0, 10.0, 5.0), -300.0, 0.0, 0.0);
        table.add(&disc(0, 30.0, 5.0), -300.0, 0.0, 0.0);
        assert!(table.by_hand);
        // Without a belt, "furthest along" is the largest X.
        let first = table.claim("a", &ALL, None, 30.0, 0.0, 0.0).unwrap();
        assert_eq!(first.uid, uid + 1);
        assert_eq!(table.pick_point(&first, Some(0.0)), [30.0, 5.0, -300.0]);
        assert!(table.complete(first.uid, "a", false, 1.0));
        assert_eq!(uids(&table), [uid]);
        assert!(table.delete(0));
        assert!(!table.delete(0));
    }

    #[test]
    fn a_part_changes_kind_only_after_three_pictures_say_so() {
        let (mut table, view) = belt();
        for now in [0.0, 0.1] {
            table.observe(&[disc(1, 0.0, 0.0)], 0.0, now, Some(&view));
        }
        table.observe(&[disc(2, 0.0, 0.0)], 0.0, 0.2, Some(&view));
        table.observe(&[disc(2, 0.0, 0.0)], 0.0, 0.3, Some(&view));
        assert_eq!(table.find(1).unwrap().kind, 1);
        // One picture says kind 1 again: the count starts over.
        table.observe(&[disc(1, 0.0, 0.0)], 0.0, 0.4, Some(&view));
        for step in 0..KIND_CHANGE_AFTER {
            assert_eq!(table.find(1).unwrap().kind, 1);
            table.observe(
                &[disc(2, 0.0, 0.0)],
                0.0,
                0.5 + step as f64 * 0.1,
                Some(&view),
            );
        }
        assert_eq!((uids(&table), table.find(1).unwrap().kind), (vec![1], 2));
        // A part of another kind beside it (not on it) is another part.
        table.observe(
            &[disc(2, 0.0, 0.0), disc(1, 8.0, 0.0)],
            0.0,
            1.0,
            Some(&view),
        );
        assert_eq!(uids(&table), [1, 2]);
        // A part someone holds keeps its kind.
        table.observe(&[disc(2, 0.0, 0.0)], 0.0, 1.1, Some(&view));
        table.claim("a", &ALL, Some(2), 30.0, 0.0, 1.2).unwrap();
        for step in 0..5 {
            table.observe(
                &[disc(1, 0.0, 0.0)],
                0.0,
                1.3 + step as f64 * 0.1,
                Some(&view),
            );
        }
        assert_eq!(table.find(1).unwrap().kind, 2);
    }

    #[test]
    fn the_view_knows_what_it_covers() {
        let view = View([
            [-100.0, -60.0],
            [100.0, -60.0],
            [100.0, 60.0],
            [-100.0, 60.0],
        ]);
        assert!(view.holds([0.0, 0.0], 10.0));
        assert!(view.holds([89.0, -49.0], 10.0));
        assert!(!view.holds([95.0, 0.0], 10.0));
        assert!(!view.holds([120.0, 0.0], 0.0));
        // The corners the other way round (a mirrored camera) cover the same area.
        let mirrored = View([
            [-100.0, 60.0],
            [100.0, 60.0],
            [100.0, -60.0],
            [-100.0, -60.0],
        ]);
        assert!(mirrored.holds([0.0, 0.0], 10.0) && !mirrored.holds([0.0, 70.0], 0.0));
    }

    fn place(x: f64, y: f64) -> (Sighted, f64) {
        (
            Sighted {
                x,
                y,
                confidence: 1.0,
                part: FoundPart::default(),
                ..Sighted::default()
            },
            -300.0,
        )
    }

    #[test]
    fn a_carton_ends_full_or_short() {
        let mut table = Table::default();
        table.set_direction([1.0, 0.0]);
        // Two cartons of two places each, put on at belt run 0 and 100.
        let a = table.add_carton(&[place(0.0, 0.0), place(30.0, 0.0)], 0.0, 0.0);
        let b = table.add_carton(&[place(0.0, 0.0), place(30.0, 0.0)], 100.0, 1.0);
        assert_eq!((a, b), (1, 2));
        assert_eq!(table.carton_count.seen, 2);
        // A place is gone once it is past X 200.
        let gone = |p: [f64; 2]| p[0] > 200.0;
        // Both places of the first carton filled.
        for _ in 0..2 {
            let p = table.claim("r", &ALL, None, 30.0, 0.0, 1.0).unwrap();
            assert_eq!(p.carton, Some(a));
            assert!(table.complete(p.uid, "r", false, 1.0));
        }
        table.settle_cartons(120.0, &gone);
        assert_eq!(table.carton_count.full, 1);
        assert_eq!(table.open_cartons(), 1);
        assert_eq!(table.carton_count.last, Some((a, CartonEnd::Full, 2, 0)));
        // One place of the second filled; the other is held, then let go past X 200.
        let p = table.claim("r", &ALL, None, 30.0, 120.0, 2.0).unwrap();
        assert!(table.complete(p.uid, "r", false, 2.0));
        let q = table.claim("r", &ALL, None, 30.0, 120.0, 2.0).unwrap();
        table.settle_cartons(400.0, &gone);
        assert_eq!(table.open_cartons(), 1, "a held place is not given up on");
        assert!(table.release(q.uid, "r", 3.0));
        table.settle_cartons(400.0, &gone);
        assert_eq!(table.carton_count.short, 1);
        assert_eq!(table.carton_count.last, Some((b, CartonEnd::Short, 2, 1)));
        assert_eq!(table.open_cartons(), 0);
    }

    #[test]
    fn a_claim_leaves_out_what_the_robot_cannot_reach_in_time() {
        let mut table = Table::default();
        table.set_direction([1.0, 0.0]);
        table.add(&disc(0, 130.0, 0.0), -300.0, 0.0, 0.0);
        // A robot at its base reaching 200 mm, flying 500 mm/s, over a belt at 100 mm/s.
        let reach = Reach {
            tool: [0.0, 0.0],
            feed: 500.0,
            radius: 200.0,
            velocity: [100.0, 0.0],
        };
        let area = Area {
            reach: Some(reach),
            ..ALL
        };
        // It meets the part near X 181 and would still be on it at X 231: past its reach.
        assert!(table.claim("r", &area, None, 30.0, 0.0, 1.0).is_none());
        // A part that has come in less far is taken: met near X 81, left at X 131.
        assert!(reach.keeps([50.0, 0.0]));
        table.add(&disc(0, 50.0, 0.0), -300.0, 0.0, 0.0);
        assert_eq!(
            table.claim("r", &area, None, 30.0, 0.0, 1.0).map(|t| t.uid),
            Some(2)
        );
        // From far upstream the robot follows the part a long way: met near X 118.
        let behind = Reach {
            tool: [-150.0, 0.0],
            ..reach
        };
        assert!(behind.keeps([50.0, 0.0]));
        assert!(!behind.keeps([110.0, 0.0]));
    }

    fn checked(x: f64, pass: bool) -> Sighted {
        Sighted {
            part: FoundPart {
                pass: Some(pass),
                ..FoundPart::default()
            },
            ..disc(0, x, 0.0)
        }
    }

    fn only(which: Which) -> Area {
        Area { which, ..ALL }
    }

    #[test]
    fn a_part_that_failed_is_only_given_to_who_asks_for_it() {
        let mut table = Table::default();
        table.set_direction([1.0, 0.0]);
        for _ in 0..CONFIRM_AFTER {
            table.observe(&[checked(50.0, false), checked(0.0, true)], 0.0, 0.0, None);
        }
        let xs = |parts: Vec<Track>| parts.iter().map(|t| t.at[0]).collect::<Vec<_>>();
        assert_eq!(xs(table.in_area(&ALL, None, 0.0, 0.0)), [0.0]);
        assert_eq!(
            xs(table.in_area(&only(Which::Failed), None, 0.0, 0.0)),
            [50.0]
        );
        assert_eq!(table.in_area(&only(Which::Any), None, 0.0, 0.0).len(), 2);
        // The failed one is further along, and still not given.
        let good = table.claim("a", &ALL, None, 30.0, 0.0, 0.0).unwrap();
        assert_eq!(good.at[0], 0.0);
        assert!(table.claim("b", &ALL, None, 30.0, 0.0, 0.0).is_none());
        let reject = table
            .claim("b", &only(Which::Failed), None, 30.0, 0.0, 0.0)
            .unwrap();
        assert_eq!(reject.part.pass, Some(false));
    }

    #[test]
    fn one_failed_picture_fails_a_part_until_three_in_a_row_pass_it() {
        let mut table = Table::default();
        let look = |table: &mut Table, pass| table.observe(&[checked(0.0, pass)], 0.0, 0.0, None);
        let given = |table: &mut Table| table.in_area(&ALL, None, 0.0, 0.0).len();
        look(&mut table, true);
        look(&mut table, true);
        assert_eq!(given(&mut table), 1);
        look(&mut table, false);
        look(&mut table, true);
        look(&mut table, true);
        assert_eq!(given(&mut table), 0);
        look(&mut table, true);
        assert_eq!(given(&mut table), 1);
        // Whoever holds it keeps the verdict it was given with.
        let held = table.claim("a", &ALL, None, 30.0, 0.0, 0.0).unwrap();
        look(&mut table, false);
        assert_eq!(table.find(held.uid).unwrap().part.pass, Some(true));
    }

    #[test]
    fn a_part_taken_through_another_job_is_not_given() {
        let mut table = Table::default();
        table.set_direction([1.0, 0.0]);
        for _ in 0..CONFIRM_AFTER {
            table.observe(&[disc(0, 0.0, 0.0), disc(0, 60.0, 0.0)], 0.0, 0.0, None);
        }
        let taken = |x: f64, length: f64| Taken {
            at: [x, 0.0],
            width: 20.0,
            length,
        };
        // The belt has run 10 mm: the first part is at 10.
        for (elsewhere, left) in [
            (taken(10.0, 20.0), 1),
            // Half a part away is still that part; further is another one.
            (taken(19.0, 20.0), 1),
            (taken(25.0, 20.0), 2),
            // Another size is another part.
            (taken(10.0, 80.0), 2),
        ] {
            table.elsewhere = vec![elsewhere];
            assert_eq!(
                table.in_area(&ALL, None, 10.0, 0.0).len(),
                left,
                "{elsewhere:?}"
            );
        }
        // What this table says of its own: held and picked parts, where the belt has them.
        table.elsewhere.clear();
        let held = table.claim("a", &ALL, None, 30.0, 10.0, 0.0).unwrap();
        assert_eq!(table.taken(10.0, 0.0), [taken(70.0, 20.0)]);
        table.complete(held.uid, "a", false, 0.0);
        assert_eq!(table.taken(30.0, 0.0), [taken(90.0, 20.0)]);
        // A claim that ran out is no longer held.
        table.claim("a", &ALL, None, 5.0, 10.0, 0.0).unwrap();
        assert_eq!(table.taken(10.0, 6.0).len(), 1);
    }
}
