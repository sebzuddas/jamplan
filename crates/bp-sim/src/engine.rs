//! One trial: waves of drones fly at the protected targets while jammers act on their links.
//!
//! A fixed-step, multi-rate loop (SIM-002, SIM-007): physics at `physics_hz`, the RF and link
//! engine at `rf_hz` (an integer divisor), in a fixed order: launches, then RF for every active
//! drone in index order, then physics. Every random draw comes from one seeded generator in that
//! order, so a trial is a pure function of its inputs and seed (RF-009, SIM-005).
//!
//! Each RF step evaluates every link of every active drone from the current positions (RF-005,
//! so burn-through emerges), draws its up or down state from the link quality (RF-006), runs the
//! failsafe timers (FLT-010) and applies the profile's response (THR-003).

use crate::drone::{Autonomy, LinkRole, Profile, Response};
use crate::link::{Jammer, jamming_dbm, noise_dbm};
use crate::vehicle::{Body, Command, Physics, Vec2};
use crate::{Frame, Rng};
use bp_geo::LonLat;
use bp_rf::Surface;
use serde::{Deserialize, Serialize};

/// A polygon as rings of lon/lat: outer ring first, then holes (even-odd rule).
pub type Polygon = Vec<Vec<LonLat>>;

/// A protected asset (AST-001): a point or an area.
#[derive(Debug, Clone)]
pub enum Shape {
    Point(LonLat),
    Area(Vec<Polygon>),
}

#[derive(Debug, Clone)]
pub struct Target {
    pub name: String,
    pub shape: Shape,
}

/// A group of identical drones in a wave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Group {
    pub profile: String,
    pub count: usize,
}

/// Where a wave's drones (and their operators) launch from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Threat directions: `distance_m` out from the assets along the wave's bearings. Use these
    /// when the real launch points lie outside the site (terrain beyond it is extrapolated).
    #[default]
    Directions,
    /// Launch sites marked on the map (layers with the `launch` role), taken in turn.
    Sites,
}

/// A launch site marked on the map.
#[derive(Debug, Clone)]
pub struct LaunchSite {
    pub name: String,
    pub at: LonLat,
}

/// A wave (THR-008), launching one drone every `spacing_s`, from either:
/// - **directions**: `distance_m` out along `bearings` threat bearings spread evenly over
///   `spread_deg` around `bearing_deg` (direction from the assets), with bearing (± `jitter_deg`)
///   and distance (±10 %) randomised; or
/// - **sites**: the launch sites in turn (all, or those named in `sites`), each launch offset
///   randomly by up to `site_jitter_m`.
///
/// Launch times are randomised too, all from the trial seed (THR-006).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Wave {
    pub groups: Vec<Group>,
    pub origin: Origin,
    /// Sites origin: names of the launch sites to use; empty means every launch site.
    pub sites: Vec<String>,
    pub site_jitter_m: f64,
    pub start_s: f64,
    pub spacing_s: f64,
    pub bearing_deg: f64,
    pub spread_deg: f64,
    pub bearings: usize,
    pub jitter_deg: f64,
    pub distance_m: f64,
    /// Overrides the profiles' cruise height above ground [m].
    pub altitude_agl_m: Option<f64>,
    /// Overrides the profiles' cruise speed [m/s].
    pub speed_m_s: Option<f64>,
}

impl Default for Wave {
    fn default() -> Self {
        Self {
            groups: vec![Group { profile: "fpv-a0".into(), count: 2 }],
            origin: Origin::Directions, sites: vec![], site_jitter_m: 30.0,
            start_s: 0.0, spacing_s: 10.0, bearing_deg: 0.0, spread_deg: 90.0, bearings: 1, jitter_deg: 10.0, distance_m: 3000.0,
            altitude_agl_m: None, speed_m_s: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Scenario {
    pub waves: Vec<Wave>,
    /// A drone within this distance of a protected asset has leaked [m].
    pub standoff_m: f64,
    pub wind_m_s: f64,
    /// Direction the wind blows from, degrees clockwise from north.
    pub wind_from_deg: f64,
    pub duration_s: f64,
    pub physics_hz: f64,
    pub rf_hz: f64,
    /// Operator antenna height above ground [m].
    pub operator_agl_m: f64,
    /// User-set excess loss on every path (VIEW-008), applied to every link and jammer.
    pub attenuation: bp_rf::Excess,
}

impl Default for Scenario {
    fn default() -> Self {
        Self { waves: vec![Wave::default()], standoff_m: 100.0, wind_m_s: 0.0, wind_from_deg: 270.0, duration_s: 600.0, physics_hz: 20.0, rf_hz: 2.0, operator_agl_m: 2.0, attenuation: bp_rf::Excess::default() }
    }
}

/// Maximum drones in one trial.
pub const MAX_DRONES: usize = 200;

impl Scenario {
    /// Every invalid setting, stated. Empty means valid.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        if let Some(e) = self.attenuation.problem() {
            p.push(e);
        }
        let n: usize = self.waves.iter().flat_map(|w| &w.groups).map(|g| g.count).sum();
        if !(1..=MAX_DRONES).contains(&n) {
            p.push(format!("a scenario has 1 to {MAX_DRONES} drones, not {n}"));
        }
        if !(self.standoff_m > 0.0) {
            p.push(format!("standoff {} m must be above 0", self.standoff_m));
        }
        if !(0.0..=40.0).contains(&self.wind_m_s) {
            p.push(format!("wind {} m/s must be 0 to 40 m/s", self.wind_m_s));
        }
        if !(self.duration_s > 0.0 && self.duration_s <= 7200.0) {
            p.push(format!("duration {} s must be above 0 and at most 7200 s", self.duration_s));
        }
        let ratio = self.physics_hz / self.rf_hz;
        if !(self.physics_hz >= 1.0 && self.physics_hz <= 200.0 && self.rf_hz > 0.0 && ratio >= 1.0 && (ratio - ratio.round()).abs() < 1e-9) {
            p.push(format!("physics rate {} Hz must be 1 to 200 Hz and a whole multiple of the RF rate {} Hz", self.physics_hz, self.rf_hz));
        }
        if !(self.operator_agl_m >= 0.0) {
            p.push("operator height must be 0 or more".into());
        }
        for (i, w) in self.waves.iter().enumerate() {
            let i = i + 1;
            if w.origin == Origin::Directions && !(w.distance_m > self.standoff_m * 1.5) {
                p.push(format!("wave {i}: launch distance {} m must be well beyond the standoff", w.distance_m));
            }
            if !(w.start_s >= 0.0 && w.spacing_s >= 0.0 && w.start_s < self.duration_s) {
                p.push(format!("wave {i}: start must be within the run and spacing 0 or more"));
            }
            if !(0.0..=1000.0).contains(&w.site_jitter_m) {
                p.push(format!("wave {i}: launch-site jitter must be 0 to 1000 m"));
            }
            if w.bearings == 0 || !(0.0..=360.0).contains(&w.spread_deg) || !(0.0..=180.0).contains(&w.jitter_deg) {
                p.push(format!("wave {i}: at least one bearing, spread 0 to 360°, jitter 0 to 180°"));
            }
            if w.altitude_agl_m.is_some_and(|a| !(a > 0.0 && a <= 3000.0)) || w.speed_m_s.is_some_and(|s| !(s > 0.0 && s <= 100.0)) {
                p.push(format!("wave {i}: altitude must be above 0 and at most 3000 m, speed above 0 and at most 100 m/s"));
            }
        }
        p
    }
}

/// What a drone is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Pending,
    Flying,
    /// On its own after link loss; links no longer matter (A4).
    Autonomous,
    Hover,
    Returning,
    Landing,
    Leaked,
    Crashed,
    Landed,
    Returned,
    /// Ran out of endurance.
    Exhausted,
}

impl Mode {
    pub fn terminal(self) -> bool {
        matches!(self, Mode::Leaked | Mode::Crashed | Mode::Landed | Mode::Returned | Mode::Exhausted)
    }
}

/// How a drone's trial ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Leaked,
    Crashed,
    Landed,
    Returned,
    Exhausted,
    /// Still flying, outside the standoff, when the run ended (held off).
    Airborne,
    NotLaunched,
}

/// Why a drone's behaviour changed: its link was jammed, or it would have been lost even
/// without jamming (range or terrain), so the loss is not credited to jamming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    Jamming,
    Range,
}

impl Outcome {
    pub fn neutralised(self) -> bool {
        matches!(self, Outcome::Crashed | Outcome::Landed | Outcome::Returned | Outcome::Exhausted)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LinkSample {
    pub role: LinkRole,
    pub q: f64,
    /// J/S [dB], −200 when nothing is in band.
    pub js_db: f64,
    pub sinr_db: f64,
    pub up: bool,
}

/// A drone's state at an RF step (and at its end).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sample {
    pub t_ms: i64,
    pub drone: u32,
    pub lon: f64,
    pub lat: f64,
    pub alt_agl_m: f64,
    pub heading_deg: f64,
    pub speed_m_s: f64,
    pub mode: Mode,
    /// Navigating on inertial or visual navigation (GNSS lost).
    pub inertial: bool,
    pub links: Vec<LinkSample>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    pub t_ms: i64,
    pub drone: u32,
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DroneResult {
    pub drone: u32,
    pub profile: String,
    pub autonomy: Autonomy,
    pub immune: bool,
    pub outcome: Outcome,
    /// Cause of the first link-loss response that changed what the drone was doing.
    pub cause: Option<Cause>,
    /// When the outcome happened [s] (end of run for airborne and not launched).
    pub t_end_s: f64,
    pub launch_s: f64,
    /// The operator stands at the launch point.
    pub launch: LonLat,
    pub aim: LonLat,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trial {
    pub seed: u64,
    pub drones: Vec<DroneResult>,
    /// Only when recorded.
    pub samples: Vec<Sample>,
    pub events: Vec<Event>,
}

/// A protected target in the local frame.
struct Local {
    aim: Vec2,
    point: Option<Vec2>,
    polygons: Vec<Vec<Vec<Vec2>>>,
}

fn ring_contains(ring: &[Vec2], p: Vec2) -> bool {
    let mut c = false;
    let n = ring.len();
    for k in 0..n {
        let (a, b) = (ring[k], ring[(k + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
    }
    c
}

fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = b - a;
    let l2 = ab.x * ab.x + ab.y * ab.y;
    let t = if l2 > 0.0 { (((p - a).x * ab.x + (p - a).y * ab.y) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (p - (a + ab * t)).len()
}

impl Local {
    fn distance(&self, p: Vec2) -> f64 {
        if let Some(q) = self.point {
            return (p - q).len();
        }
        if self.polygons.iter().any(|poly| poly.iter().filter(|r| ring_contains(r, p)).count() % 2 == 1) {
            return 0.0;
        }
        self.polygons
            .iter()
            .flatten()
            .flat_map(|r| (0..r.len()).map(move |k| segment_distance(p, r[k], r[(k + 1) % r.len()])))
            .fold(f64::INFINITY, f64::min)
    }
}

/// A drone in the plan: its profile and where it sits in its wave.
struct Planned {
    profile: usize,
    wave: usize,
    /// Index in the wave.
    k: usize,
}

/// A configured simulation: terrain, targets, jammers, scenario and drone profiles.
pub struct Sim<'a> {
    surface: Surface<'a>,
    frame: Frame,
    targets: Vec<Local>,
    centre: Vec2,
    jammers: Vec<Jammer>,
    scenario: Scenario,
    profiles: Vec<Profile>,
    plan: Vec<Planned>,
    /// Per wave: its launch sites in the local frame (sites origin only).
    wave_sites: Vec<Vec<Vec2>>,
}

/// One drone while a trial runs.
struct Drone {
    profile: usize,
    launch: Vec2,
    aim: Vec2,
    t_launch: f64,
    alt: f64,
    speed: f64,
    body: Option<Body>,
    mode: Mode,
    down_since: Vec<Option<f64>>,
    triggered: Vec<bool>,
    /// The link whose loss is holding it in a hover.
    hold: Option<(usize, Vec2)>,
    /// Inertial navigation since (time, drift direction).
    inertial: Option<(f64, Vec2)>,
    end: Option<f64>,
    cause: Option<Cause>,
    /// Waypoints still to fly; the last is the aim.
    route: Vec<Vec2>,
    /// Centres of areas where it sensed jamming, avoided from then on.
    hot: Vec<Vec2>,
    evade: Option<Evade>,
    /// Sensed J/N at the previous RF step (time, dB), for its rate of change.
    last_jn: Option<(f64, f64)>,
    /// The side a detour proved to work on (+1 right, −1 left), used for later detours.
    good_side: Option<f64>,
    /// Its own stream for routing, so routing never shifts the trial's other draws.
    nav_rng: Rng,
}

/// A detour in progress.
struct Evade {
    since: f64,
    /// +1 right of the bearing to the aim, −1 left.
    side: f64,
    start_jn_db: f64,
    /// Rate of rise of J/N when the detour began [dB/s].
    start_rate: f64,
    /// The probe is over: the side is settled.
    settled: bool,
}

/// Most remembered jamming areas per drone.
const MAX_HOT: usize = 8;

/// The routing stream of drone `i` in the trial with `seed`.
fn nav_seed(seed: u64, i: usize) -> u64 {
    seed ^ (i as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03)
}

/// Launch to aim through `waypoints` points spread evenly along the line, each offset sideways by
/// up to `weave_m`.
fn weave_route(launch: Vec2, aim: Vec2, nav: &crate::drone::Nav, rng: &mut Rng) -> Vec<Vec2> {
    let d = aim - launch;
    let side = Vec2::from_bearing(d.bearing() + 90.0);
    let n = nav.waypoints;
    let mut route: Vec<Vec2> = (1..=n).map(|k| launch + d * (k as f64 / (n + 1) as f64) + side * (nav.weave_m * rng.signed())).collect();
    route.push(aim);
    route
}

fn dot(a: Vec2, b: Vec2) -> f64 {
    a.x * b.x + a.y * b.y
}

/// A route from `pos` to `aim` that first turns `detour_deg` to `side`, then passes each
/// remembered jamming area (radius `r`) on that side.
fn detour(pos: Vec2, aim: Vec2, hot: &[Vec2], a: &crate::drone::Avoid, side: f64) -> Vec<Vec2> {
    let r = a.memory_m;
    let first = pos + Vec2::from_bearing((aim - pos).bearing() + side * a.detour_deg) * r;
    let mut route = vec![first];
    let mut from = first;
    for _ in 0..MAX_HOT {
        let leg = aim - from;
        let len = leg.len();
        if len < 1.0 {
            break;
        }
        let u = leg * (1.0 / len);
        // The nearest remembered area the next leg passes through, before the aim.
        let hit = hot
            .iter()
            .filter_map(|&c| {
                let s = dot(c - from, u);
                let off = (c - from - u * s).len();
                (s > 0.0 && s < len && off < 1.2 * r).then_some((s, c))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0));
        let Some((_, c)) = hit else { break };
        let w = c + Vec2::from_bearing(u.bearing() + side * 90.0) * (1.5 * r);
        route.push(w);
        from = w;
    }
    route.push(aim);
    route
}

/// Arrival tolerance for return to launch [m].
const HOME_M: f64 = 30.0;
/// Touchdown height [m].
const TOUCHDOWN_M: f64 = 0.5;

impl<'a> Sim<'a> {
    pub fn new(
        surface: Surface<'a>,
        targets: &[Target],
        launch_sites: &[LaunchSite],
        jammers: Vec<Jammer>,
        scenario: Scenario,
        profiles: &[Profile],
    ) -> Result<Self, String> {
        let mut problems = scenario.problems();
        if targets.is_empty() {
            problems.push("no protected asset: give the asset role to a layer (or add an area of interest)".into());
        }
        let mut wave_sites_ll: Vec<Vec<LonLat>> = Vec::new();
        for (i, w) in scenario.waves.iter().enumerate() {
            let chosen: Vec<LonLat> = launch_sites.iter().filter(|s| w.sites.is_empty() || w.sites.contains(&s.name)).map(|s| s.at).collect();
            if w.origin == Origin::Sites {
                if launch_sites.is_empty() {
                    problems.push(format!("wave {}: launches from launch sites, but none is marked on the map", i + 1));
                } else if chosen.is_empty() {
                    problems.push(format!("wave {}: none of its launch sites ({}) exists", i + 1, w.sites.join(", ")));
                }
            }
            wave_sites_ll.push(if w.origin == Origin::Sites { chosen } else { vec![] });
        }
        let mut used: Vec<Profile> = Vec::new();
        let mut plan = Vec::new();
        for (w, wave) in scenario.waves.iter().enumerate() {
            let mut k = 0;
            for g in &wave.groups {
                let Some(p) = profiles.iter().find(|p| p.id == g.profile) else {
                    problems.push(format!("unknown drone profile {}", g.profile));
                    continue;
                };
                problems.extend(p.problems());
                let idx = used.iter().position(|u| u.id == p.id).unwrap_or_else(|| {
                    used.push(p.clone());
                    used.len() - 1
                });
                for _ in 0..g.count {
                    plan.push(Planned { profile: idx, wave: w, k });
                    k += 1;
                }
            }
        }
        problems.dedup();
        if !problems.is_empty() {
            return Err(problems.join("\n"));
        }

        // Local frame on the first target; each target aims at its point or its first outer ring's
        // vertex average.
        let aim_of = |t: &Target| -> Option<LonLat> {
            match &t.shape {
                Shape::Point(p) => Some(*p),
                Shape::Area(polys) => {
                    let ring = polys.first()?.first().filter(|r| !r.is_empty())?;
                    let n = ring.len() as f64;
                    Some(LonLat { lon: ring.iter().map(|p| p.lon).sum::<f64>() / n, lat: ring.iter().map(|p| p.lat).sum::<f64>() / n })
                }
            }
        };
        let aims: Vec<LonLat> = targets.iter().map(|t| aim_of(t).ok_or_else(|| format!("asset “{}” has no geometry", t.name))).collect::<Result<_, _>>()?;
        let frame = Frame::new(aims[0]);
        let locals: Vec<Local> = targets
            .iter()
            .zip(&aims)
            .map(|(t, a)| Local {
                aim: frame.to_local(*a),
                point: match t.shape {
                    Shape::Point(p) => Some(frame.to_local(p)),
                    Shape::Area(_) => None,
                },
                polygons: match &t.shape {
                    Shape::Area(polys) => polys.iter().map(|poly| poly.iter().map(|r| r.iter().map(|p| frame.to_local(*p)).collect()).collect()).collect(),
                    Shape::Point(_) => vec![],
                },
            })
            .collect();
        let n = locals.len() as f64;
        let centre = Vec2 { x: locals.iter().map(|l| l.aim.x).sum::<f64>() / n, y: locals.iter().map(|l| l.aim.y).sum::<f64>() / n };
        let wave_sites = wave_sites_ll.iter().map(|ss| ss.iter().map(|p| frame.to_local(*p)).collect()).collect();
        let surface = surface.with_excess(scenario.attenuation);
        Ok(Self { surface, frame, targets: locals, centre, jammers, scenario, profiles: used, plan, wave_sites })
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }
    pub fn drones(&self) -> usize {
        self.plan.len()
    }
    pub fn profile_of(&self, drone: usize) -> &Profile {
        &self.profiles[self.plan[drone].profile]
    }

    fn distance_to_targets(&self, p: Vec2) -> f64 {
        self.targets.iter().map(|t| t.distance(p)).fold(f64::INFINITY, f64::min)
    }

    /// Run one trial. With `record`, every drone's state at each RF step and every event is kept.
    pub fn trial(&self, seed: u64, record: bool) -> Trial {
        let sc = &self.scenario;
        let mut rng = Rng::new(seed);
        let wind = Vec2::from_bearing(sc.wind_from_deg + 180.0) * sc.wind_m_s;
        let dt = 1.0 / sc.physics_hz;
        let rf_every = (sc.physics_hz / sc.rf_hz).round() as usize;
        let steps = (sc.duration_s * sc.physics_hz).round() as usize;
        let op_h = sc.operator_agl_m;

        // Lay out the drones (draws in plan order).
        let mut drones: Vec<Drone> = self
            .plan
            .iter()
            .enumerate()
            .map(|(i, pl)| {
                let w = &sc.waves[pl.wave];
                let p = &self.profiles[pl.profile];
                // Three draws per drone whatever the origin, so the stream does not depend on it.
                let (r1, r2, r3) = (rng.signed(), rng.signed(), rng.unit());
                let launch = match w.origin {
                    Origin::Directions => {
                        let b = pl.k % w.bearings;
                        let spread = if w.bearings > 1 { w.spread_deg * (b as f64 / (w.bearings - 1) as f64 - 0.5) } else { 0.0 };
                        let bearing = w.bearing_deg + spread + w.jitter_deg * r1;
                        self.centre + Vec2::from_bearing(bearing) * (w.distance_m * (1.0 + 0.1 * r2))
                    }
                    Origin::Sites => {
                        let sites = &self.wave_sites[pl.wave];
                        let offset = Vec2::from_bearing(180.0 * (r1 + 1.0)) * (w.site_jitter_m * (0.5 * (r2 + 1.0)).sqrt());
                        sites[pl.k % sites.len()] + offset
                    }
                };
                let t_launch = w.start_s + pl.k as f64 * w.spacing_s + 0.5 * w.spacing_s * r3;
                let aim = self.targets.iter().map(|t| t.aim).min_by(|a, b| (*a - launch).len().total_cmp(&(*b - launch).len())).unwrap_or(self.centre);
                let mut nav_rng = Rng::new(nav_seed(seed, i));
                let route = weave_route(launch, aim, &p.nav, &mut nav_rng);
                Drone {
                    profile: pl.profile, launch, aim, t_launch,
                    alt: w.altitude_agl_m.unwrap_or(p.cruise_agl_m),
                    speed: w.speed_m_s.unwrap_or_else(|| p.airframe.cruise_m_s()),
                    body: None, mode: Mode::Pending,
                    down_since: vec![None; p.links.len()], triggered: vec![false; p.links.len()],
                    hold: None, inertial: None, end: None, cause: None,
                    route, hot: Vec::new(), evade: None, last_jn: None, good_side: None, nav_rng,
                }
            })
            .collect();

        let mut samples = Vec::new();
        let mut events = Vec::new();
        let ms = |t: f64| (t * 1000.0).round() as i64;
        let mut event = |t: f64, d: usize, kind: &str, detail: String| {
            if record {
                events.push(Event { t_ms: ms(t), drone: d as u32, kind: kind.into(), detail });
            }
        };

        for s in 0..=steps {
            let t = s as f64 * dt;
            // 1. Launches.
            for (i, d) in drones.iter_mut().enumerate() {
                if d.mode == Mode::Pending && t >= d.t_launch {
                    let p = &self.profiles[d.profile];
                    d.body = Some(p.airframe.spawn(d.launch, d.alt, (d.route[0] - d.launch).bearing()));
                    d.mode = Mode::Flying;
                    event(t, i, "launch", p.name.clone());
                }
            }
            // 2. RF and links.
            if s % rf_every == 0 {
                for (i, d) in drones.iter_mut().enumerate() {
                    let Some(body) = &d.body else { continue };
                    if d.mode.terminal() {
                        continue;
                    }
                    let st = body.state();
                    let p = &self.profiles[d.profile];
                    let (pos, op) = (self.frame.to_lonlat(st.pos), self.frame.to_lonlat(d.launch));
                    let mut links = Vec::with_capacity(p.links.len());
                    // Strongest jamming-to-noise ratio on a receiver on the drone [dB].
                    let mut sensed_jn = f64::NEG_INFINITY;
                    for (li, l) in p.links.iter().enumerate() {
                        let (s_dbm, rx, rx_h) = match l.role {
                            LinkRole::Command => (l.power_dbm - bp_rf::path_loss_db(self.surface, op, op_h, pos, st.alt_agl_m, l.freq_mhz), pos, st.alt_agl_m),
                            LinkRole::Video => (l.power_dbm - bp_rf::path_loss_db(self.surface, pos, st.alt_agl_m, op, op_h, l.freq_mhz), op, op_h),
                            LinkRole::Gnss => (l.power_dbm, pos, st.alt_agl_m),
                        };
                        let j = jamming_dbm(self.surface, &self.jammers, rx, rx_h, l.freq_mhz, l.bandwidth_mhz);
                        // The receive antenna's gain applies to the wanted signal and the jamming alike.
                        let noise = noise_dbm(l.bandwidth_mhz, l.noise_figure_db);
                        let q = l.model.quality(s_dbm + l.rx_gain_dbi, j + l.rx_gain_dbi, noise);
                        if l.role != LinkRole::Video {
                            sensed_jn = sensed_jn.max(j + l.rx_gain_dbi - noise);
                        }
                        let up = rng.unit() < q.q;
                        links.push(LinkSample { role: l.role, q: q.q, js_db: q.js_db.max(-200.0), sinr_db: q.sinr_db, up });

                        let role = format!("{:?}", l.role).to_lowercase();
                        if up {
                            if d.down_since[li].take().is_some() {
                                event(t, i, "link_up", role.clone());
                            }
                            d.triggered[li] = false;
                            if d.mode == Mode::Hover && d.hold.is_some_and(|(h, _)| h == li) {
                                d.mode = Mode::Flying;
                                d.hold = None;
                                event(t, i, "resumed", role.clone());
                            }
                            if l.role == LinkRole::Gnss && l.response == Response::Inertial && d.inertial.take().is_some() {
                                event(t, i, "gnss_restored", String::new());
                            }
                            continue;
                        }
                        let since = *d.down_since[li].get_or_insert_with(|| {
                            event(t, i, "link_down", format!("{role} (J/S {:.1} dB)", q.js_db));
                            t
                        });
                        if d.triggered[li] || t - since < l.failsafe_s || d.mode == Mode::Autonomous {
                            continue;
                        }
                        d.triggered[li] = true;
                        let before = d.mode;
                        match l.response {
                            Response::Continue => {}
                            Response::Crash => d.mode = Mode::Crashed,
                            Response::Land if d.mode != Mode::Landing => d.mode = Mode::Landing,
                            Response::ReturnToLaunch if matches!(d.mode, Mode::Flying | Mode::Hover) => d.mode = Mode::Returning,
                            Response::Hover if d.mode == Mode::Flying => {
                                d.mode = Mode::Hover;
                                d.hold = Some((li, st.pos));
                            }
                            Response::Autonomous if matches!(d.mode, Mode::Flying | Mode::Hover) => d.mode = Mode::Autonomous,
                            Response::Inertial if d.inertial.is_none() => {
                                let dir = Vec2::from_bearing(360.0 * rng.unit());
                                d.inertial = Some((t, dir));
                                event(t, i, "inertial", format!("drift {:.1} m/s", p.drift_m_s));
                            }
                            _ => {}
                        }
                        if d.mode != before || (l.response == Response::Inertial && d.cause.is_none()) {
                            // Jamming is the cause only if it takes away more link quality than
                            // range and terrain do (so never without jammers in band).
                            let clear = l.model.quality(s_dbm + l.rx_gain_dbi, f64::NEG_INFINITY, noise).q;
                            let cause = if clear - q.q > 1.0 - clear { Cause::Jamming } else { Cause::Range };
                            d.cause.get_or_insert(cause);
                            let why = if cause == Cause::Range { "range or terrain" } else { "jamming" };
                            event(t, i, "failsafe", format!("{role} lost for {:.1} s ({why}): {:?}", t - since, l.response));
                            if d.mode == Mode::Crashed {
                                d.end = Some(t);
                                event(t, i, "crashed", String::new());
                            }
                        }
                    }
                    // Reactive routing: detour around jamming sensed on the drone while it flies its
                    // route. It cannot tell where the jammer is, only how strong it is: it turns to one
                    // side, and if J/N then rises faster than before the turn, the jammer is on that
                    // side, so it goes round the other way and remembers that.
                    let rate = d.last_jn.filter(|(t0, _)| t > *t0).map_or(0.0, |(t0, jn0)| (sensed_jn - jn0) / (t - t0));
                    if sensed_jn.is_finite() {
                        d.last_jn = Some((t, sensed_jn));
                    }
                    if d.mode == Mode::Flying
                        && let Some(av) = &p.nav.avoid
                    {
                        let pos = st.pos;
                        if sensed_jn >= av.detect_jn_db {
                            match &mut d.evade {
                                None => {
                                    let centre = pos + (d.aim - pos).unit() * av.memory_m;
                                    if d.hot.len() < MAX_HOT && !d.hot.iter().any(|h| (*h - centre).len() < av.memory_m) {
                                        d.hot.push(centre);
                                    }
                                    let side = d.good_side.unwrap_or_else(|| if d.nav_rng.unit() < 0.5 { -1.0 } else { 1.0 });
                                    d.route = detour(pos, d.aim, &d.hot, av, side);
                                    d.evade = Some(Evade { since: t, side, start_jn_db: sensed_jn, start_rate: rate.max(0.0), settled: d.good_side.is_some() });
                                    event(t, i, "evade", format!("J/N {sensed_jn:.1} dB: detour {}", if side > 0.0 { "right" } else { "left" }));
                                }
                                Some(e) if !e.settled && t - e.since >= av.probe_s => {
                                    e.settled = true;
                                    let probed = (sensed_jn - e.start_jn_db) / (t - e.since);
                                    if probed > e.start_rate {
                                        // Worse on this side: the jammer lies there. Shift the area
                                        // towards it and go round the other way.
                                        let toward = Vec2::from_bearing((d.aim - pos).bearing() + e.side * 90.0);
                                        if let Some(h) = d.hot.last_mut() {
                                            *h = *h + toward * (0.5 * av.memory_m);
                                        }
                                        e.side = -e.side;
                                        d.route = detour(pos, d.aim, &d.hot, av, e.side);
                                        event(t, i, "evade", format!("J/N rising faster ({probed:.2} dB/s): other side"));
                                    }
                                    d.good_side = Some(e.side);
                                }
                                Some(_) => {}
                            }
                        } else if sensed_jn < av.detect_jn_db - 3.0 {
                            d.evade = None;
                        }
                    }
                    if record {
                        let st = body.state();
                        samples.push(sample(&self.frame, t, i, &st, d.mode, d.inertial.is_some(), links));
                    }
                }
            }
            if s == steps || drones.iter().all(|d| d.mode.terminal()) {
                break;
            }
            // 3. Physics, then the end conditions.
            for (i, d) in drones.iter_mut().enumerate() {
                if d.mode == Mode::Pending || d.mode.terminal() {
                    continue;
                }
                let p = &self.profiles[d.profile];
                let Some(body) = d.body.as_mut() else { continue };
                let pos = body.state().pos;
                let nav_error = d.inertial.map_or(Vec2::ZERO, |(t0, dir)| dir * (p.drift_m_s * (t - t0)));
                let cmd = match d.mode {
                    Mode::Hover => Command { target: d.hold.map_or(pos, |h| h.1), alt_agl_m: d.alt, speed_m_s: d.speed },
                    Mode::Returning => Command { target: d.launch - nav_error, alt_agl_m: d.alt, speed_m_s: d.speed },
                    Mode::Landing => Command { target: pos, alt_agl_m: 0.0, speed_m_s: d.speed },
                    Mode::Flying => {
                        // Next waypoint once this one is reached (the aim is never dropped).
                        let arrive = (3.0 * d.speed).max(40.0);
                        if d.route.len() > 1 && (pos - d.route[0]).len() <= arrive {
                            d.route.remove(0);
                        }
                        Command { target: d.route[0] - nav_error, alt_agl_m: d.alt, speed_m_s: d.speed }
                    }
                    // Terminal homing and the rest go straight for the aim.
                    _ => Command { target: d.aim - nav_error, alt_agl_m: d.alt, speed_m_s: d.speed },
                };
                body.step(&cmd, wind, dt);
                let st = body.state();
                let tn = t + dt;
                let end = if self.distance_to_targets(st.pos) <= sc.standoff_m {
                    Some((Mode::Leaked, "leaked"))
                } else if d.mode == Mode::Landing && st.alt_agl_m <= TOUCHDOWN_M {
                    Some((Mode::Landed, "landed"))
                } else if d.mode == Mode::Returning && (st.pos - d.launch).len() <= HOME_M {
                    Some((Mode::Returned, "returned"))
                } else if tn - d.t_launch >= p.endurance_s {
                    Some((Mode::Exhausted, "exhausted"))
                } else {
                    None
                };
                if let Some((mode, kind)) = end {
                    d.mode = mode;
                    d.end = Some(tn);
                    event(tn, i, kind, String::new());
                    if record {
                        samples.push(sample(&self.frame, tn, i, &st, mode, d.inertial.is_some(), vec![]));
                    }
                }
            }
        }

        let duration = sc.duration_s;
        let results = drones
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let p = &self.profiles[d.profile];
                let outcome = match d.mode {
                    Mode::Pending => Outcome::NotLaunched,
                    Mode::Leaked => Outcome::Leaked,
                    Mode::Crashed => Outcome::Crashed,
                    Mode::Landed => Outcome::Landed,
                    Mode::Returned => Outcome::Returned,
                    Mode::Exhausted => Outcome::Exhausted,
                    _ => Outcome::Airborne,
                };
                DroneResult {
                    drone: i as u32, profile: p.id.clone(), autonomy: p.autonomy, immune: p.immune(), outcome,
                    cause: d.cause, t_end_s: d.end.unwrap_or(duration), launch_s: d.t_launch,
                    launch: self.frame.to_lonlat(d.launch), aim: self.frame.to_lonlat(d.aim),
                }
            })
            .collect();
        Trial { seed, drones: results, samples, events }
    }
}

fn sample(frame: &Frame, t: f64, i: usize, st: &crate::vehicle::State, mode: Mode, inertial: bool, links: Vec<LinkSample>) -> Sample {
    let ll = frame.to_lonlat(st.pos);
    Sample {
        t_ms: (t * 1000.0).round() as i64, drone: i as u32, lon: ll.lon, lat: ll.lat, alt_agl_m: st.alt_agl_m,
        heading_deg: st.heading_deg, speed_m_s: st.vel.len(), mode, inertial, links,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drone::{Avoid, DroneLink, Nav, profile, profiles};
    use crate::link::{LinkModel, RateStep};
    use bp_rf::{Beam, fspl_db};
    use bp_terrain::Dem;
    use bp_world::Strategy;

    const ASSET: LonLat = LonLat { lon: 0.0, lat: 51.0 };

    fn target() -> Vec<Target> {
        vec![Target { name: "asset".into(), shape: Shape::Point(ASSET) }]
    }
    fn jammer(freq_mhz: f64, bandwidth_mhz: f64, eirp_dbm: f64, height_agl_m: f64) -> Jammer {
        Jammer { at: ASSET, height_agl_m, freq_mhz, bandwidth_mhz, eirp_dbm, beam: Beam::Omni, strategy: Strategy::Barrage }
    }
    fn scenario(groups: &[(&str, usize)]) -> Scenario {
        Scenario {
            waves: vec![Wave { groups: groups.iter().map(|(p, c)| Group { profile: (*p).into(), count: *c }).collect(), ..Wave::default() }],
            duration_s: 400.0,
            ..Scenario::default()
        }
    }
    fn outcomes(t: &Trial) -> Vec<(String, Outcome)> {
        t.drones.iter().map(|d| (d.profile.clone(), d.outcome)).collect()
    }

    /// With no jammers every drone reaches the asset; with strong in-band jammers at the asset an
    /// A0 FPV loses its fixed-channel command link and drops, an A4 switches to terminal homing
    /// and still leaks, and an A5 (fibre) is untouched (V-7, THR-004).
    #[test]
    fn jamming_stops_a0_but_not_a4_or_a5() {
        let dem = Dem::default();
        let sc = scenario(&[("fpv-a0", 1), ("fpv-a4", 1), ("fpv-a5", 1)]);
        let quiet = Sim::new(Surface::terrain(&dem), &target(), &[], vec![], sc.clone(), &profiles()).unwrap().trial(7, false);
        assert!(quiet.drones.iter().all(|d| d.outcome == Outcome::Leaked), "{:?}", outcomes(&quiet));

        let jammers = vec![jammer(868.0, 2.0, 50.0, 10.0), jammer(2440.0, 80.0, 50.0, 10.0), jammer(5800.0, 40.0, 50.0, 10.0)];
        let jammed = Sim::new(Surface::terrain(&dem), &target(), &[], jammers, sc, &profiles()).unwrap().trial(7, true);
        let o = outcomes(&jammed);
        assert_eq!(o[0], ("fpv-a0".into(), Outcome::Crashed), "{o:?}");
        assert_eq!(o[1], ("fpv-a4".into(), Outcome::Leaked), "{o:?}");
        assert_eq!(o[2], ("fpv-a5".into(), Outcome::Leaked), "{o:?}");
        assert!(jammed.drones[2].immune);
        assert_eq!((jammed.drones[0].cause, jammed.drones[1].cause, jammed.drones[2].cause), (Some(Cause::Jamming), Some(Cause::Jamming), None));
        assert!(jammed.events.iter().any(|e| e.drone == 1 && e.kind == "failsafe" && e.detail.contains("Autonomous")));
    }

    /// V-4 (RF-005, burn-through): a drone flies out from its operator towards a jammer, loses its
    /// command link, returns to launch and regains the link when the wanted signal again exceeds
    /// the jamming by the required margin: at the analytic distance, within one RF step of flight.
    #[test]
    fn v4_burn_through_on_return() {
        let dem = Dem::default();
        let mut p = profile("fpv-a0").unwrap();
        p.id = "scripted".into();
        p.nav = crate::drone::Nav::direct(); // the oracle needs one straight line
        p.links = vec![DroneLink {
            failsafe_s: 0.0, response: Response::ReturnToLaunch, power_dbm: 27.0,
            model: LinkModel::Digital { steps: vec![RateStep { rate_kbps: 50.0, sinr50_db: 5.0 }], width_db: 0.01, processing_gain_db: 0.0, frame_ms: 20.0 },
            ..profile("fpv-a0").unwrap().links[0].clone()
        }];
        let mut sc = scenario(&[("scripted", 1)]);
        sc.waves[0].jitter_deg = 0.0;
        sc.operator_agl_m = 30.0; // all antennas at 30 m: clear paths, free-space loss only
        let sim = Sim::new(Surface::terrain(&dem), &target(), &[], vec![jammer(868.0, 0.5, 40.0, 30.0)], sc, &[p]).unwrap();
        let t = sim.trial(3, true);
        assert_eq!(t.drones[0].outcome, Outcome::Returned, "{:?}", t.events);

        // Free space on one line: S − J = 5 dB where 20·log((D − x)/x) = 5 − 27 + 40.
        let f = sim.frame();
        let launch = f.to_local(t.drones[0].launch);
        let d_total = launch.len();
        let x_star = d_total / (1.0 + 10f64.powf((5.0 - 27.0 + 40.0) / 20.0));
        assert!(((27.0 - fspl_db(868.0, x_star / 1000.0)) - (40.0 - fspl_db(868.0, (d_total - x_star) / 1000.0)) - 5.0).abs() < 1e-9);
        let at = |kind: &str| {
            let e = t.events.iter().find(|e| e.kind == kind).unwrap_or_else(|| panic!("no {kind} in {:?}", t.events));
            let s = t.samples.iter().find(|s| s.t_ms == e.t_ms).unwrap();
            (f.to_local(LonLat { lon: s.lon, lat: s.lat }) - launch).len()
        };
        let step_m = 0.8 * 30.0 / 2.0; // cruise speed × RF interval
        let (lost, regained) = (at("link_down"), at("link_up"));
        assert!(lost >= x_star && lost - x_star <= step_m + 1.0, "lost at {lost:.1} m, analytic {x_star:.1} m");
        assert!(regained <= x_star && x_star - regained <= step_m + 1.0, "regained at {regained:.1} m, analytic {x_star:.1} m");
    }

    /// Drones launch from the marked launch sites in turn (operators stand there), within the jitter.
    #[test]
    fn launch_sites_are_used_in_turn() {
        let dem = Dem::default();
        let f = Frame::new(ASSET);
        let sites = [
            LaunchSite { name: "north".into(), at: f.to_lonlat(Vec2 { x: 0.0, y: 2000.0 }) },
            LaunchSite { name: "east".into(), at: f.to_lonlat(Vec2 { x: 1500.0, y: 0.0 }) },
        ];
        let mut sc = scenario(&[("fpv-a0", 4)]);
        sc.waves[0].origin = Origin::Sites;
        let sim = Sim::new(Surface::terrain(&dem), &target(), &sites, vec![], sc.clone(), &profiles()).unwrap();
        let t = sim.trial(5, false);
        for (i, d) in t.drones.iter().enumerate() {
            let site = f.to_local(sites[i % 2].at);
            assert!((f.to_local(d.launch) - site).len() <= 30.0 + 1e-6, "drone {i}");
            assert_eq!(d.outcome, Outcome::Leaked);
        }
        sc.waves[0].sites = vec!["east".into()];
        let t = Sim::new(Surface::terrain(&dem), &target(), &sites, vec![], sc.clone(), &profiles()).unwrap().trial(5, false);
        assert!(t.drones.iter().all(|d| (f.to_local(d.launch) - f.to_local(sites[1].at)).len() <= 30.0 + 1e-6));
        // Sites origin with no launch sites is refused.
        let e = Sim::new(Surface::terrain(&dem), &target(), &[], vec![], sc, &profiles()).err().unwrap();
        assert!(e.contains("launch sites"), "{e}");
    }

    /// V-6 (RF-009, SIM-005): the same seed gives an identical trial; another seed differs.
    #[test]
    fn v6_same_seed_same_trial() {
        let dem = Dem::default();
        let mut sc = scenario(&[("fpv-a0", 2), ("fw-a3", 1)]);
        sc.waves[0].bearings = 2;
        let sim = Sim::new(Surface::terrain(&dem), &target(), &[], vec![jammer(868.0, 2.0, 40.0, 10.0), jammer(1575.42, 20.0, 40.0, 10.0)], sc, &profiles()).unwrap();
        assert_eq!(sim.trial(11, true), sim.trial(11, true));
        assert_ne!(sim.trial(11, true).samples, sim.trial(12, true).samples);
    }

    /// Track of drone 0 in the local frame.
    fn track(sim: &Sim, t: &Trial) -> Vec<Vec2> {
        t.samples.iter().filter(|s| s.drone == 0).map(|s| sim.frame().to_local(LonLat { lon: s.lon, lat: s.lat })).collect()
    }
    /// Distance from `p` to the line through `a` and `b`.
    fn off_line(p: Vec2, a: Vec2, b: Vec2) -> f64 {
        let u = (b - a).unit();
        (p - a - u * dot(p - a, u)).len()
    }

    /// Reactive routing, no jammers: the drone weaves (it leaves the straight line) but stays
    /// within the weave corridor, and still reaches the asset.
    #[test]
    fn routing_weaves_within_its_corridor() {
        let dem = Dem::default();
        let sim = Sim::new(Surface::terrain(&dem), &target(), &[], vec![], scenario(&[("fpv-a0", 1)]), &profiles()).unwrap();
        let t = sim.trial(11, true);
        assert_eq!(t.drones[0].outcome, Outcome::Leaked);
        let (launch, aim) = (sim.frame().to_local(t.drones[0].launch), sim.frame().to_local(t.drones[0].aim));
        let widest = track(&sim, &t).iter().map(|&p| off_line(p, launch, aim)).fold(0.0, f64::max);
        let weave = Nav::default().weave_m;
        assert!(widest > 10.0 && widest <= weave + 60.0, "widest offset {widest:.0} m, weave {weave} m");
        assert!(!t.events.iter().any(|e| e.kind == "evade"));
    }

    /// Reactive routing, a jammer off to one side of the approach: an avoiding drone senses it,
    /// detours and passes it further away than the same drone flying on regardless. An A5 (fibre)
    /// has nothing to sense with and never detours.
    #[test]
    fn routing_detours_around_sensed_jamming() {
        let dem = Dem::default();
        let mut sc = scenario(&[("probe", 1)]);
        sc.waves[0].jitter_deg = 0.0;
        sc.waves[0].distance_m = 4000.0;
        // A GNSS jammer 1.5 km out from the asset on the approach (wave bearing 0°: from the north).
        let at = LonLat { lon: ASSET.lon + 0.002, lat: ASSET.lat + 1500.0 / 111_320.0 };
        // −11 dBm EIRP: GNSS lock is lost within about 300 m (J/S 33 dB), sensed from about 530 m (J/N 6 dB).
        let gnss_jammer = Jammer { at, ..jammer(1575.42, 10.0, -11.0, 10.0) };
        // Closest approach to the jammer, mean over seeds (the first turn's side is random), and
        // how many trials detoured.
        let closest = |nav: Nav| {
            let mut p = profile("fw-a2").unwrap();
            p.id = "probe".into();
            p.nav = nav;
            let sim = Sim::new(Surface::terrain(&dem), &target(), &[], vec![gnss_jammer], sc.clone(), &[p]).unwrap();
            let j = sim.frame().to_local(at);
            let (mut sum, mut evaded) = (0.0, 0);
            for seed in 1..=10 {
                let t = sim.trial(seed, true);
                sum += track(&sim, &t).iter().map(|&q| (q - j).len()).fold(f64::INFINITY, f64::min);
                evaded += usize::from(t.events.iter().any(|e| e.kind == "evade"));
            }
            (sum / 10.0, evaded)
        };
        let (direct, none) = closest(Nav { avoid: None, ..Nav::direct() });
        let (avoiding, evaded) = closest(Nav { avoid: Some(Avoid::default()), ..Nav::direct() });
        assert_eq!(none, 0);
        assert_eq!(evaded, 10, "every avoiding trial should detour");
        assert!(avoiding > direct + 150.0, "mean closest approach {avoiding:.0} m avoiding vs {direct:.0} m direct");

        let mut sc5 = sc.clone();
        sc5.waves[0].groups = vec![Group { profile: "fpv-a5".into(), count: 1 }];
        let t = Sim::new(Surface::terrain(&dem), &target(), &[], vec![gnss_jammer], sc5, &profiles()).unwrap().trial(5, true);
        assert!(!t.events.iter().any(|e| e.kind == "evade"));
    }

    /// Routing draws come from each drone's own stream: the same seed gives the same tracks.
    #[test]
    fn routing_is_seeded() {
        let dem = Dem::default();
        let sim = Sim::new(Surface::terrain(&dem), &target(), &[], vec![], scenario(&[("fpv-a0", 2), ("fw-a2", 1)]), &profiles()).unwrap();
        assert_eq!(sim.trial(9, true).samples, sim.trial(9, true).samples);
        assert_ne!(sim.trial(9, true).samples, sim.trial(10, true).samples);
    }
}
