//! Link model (RF-002 to RF-006, RF-027 to RF-029): from received powers to link quality.
//!
//! Propagation (`bp_rf::path_loss_db`) gives the wanted power S and each jammer's power at the
//! victim receiver. Jammers are summed in linear power after their in-band factor (RF-003,
//! JAM-012). The link model then maps S, J and noise to a quality in [0, 1]:
//!
//! - **Analog** (RF-027): FM capture. When S exceeds J by the capture ratio the jammer is
//!   suppressed; when J exceeds S by it the receiver locks onto the jammer (quality 0); in between
//!   quality follows a logistic curve in SINR. For video the quality is a picture score; for
//!   command it is the probability of correct reception.
//! - **Digital** (RF-028): processing gain (spreading or hopping, RF-004) adds to SINR; each rate
//!   step has a sharp packet-error curve; the link uses the fastest step with PER under 10 %, and
//!   throughput and added latency follow from its PER. Quality is 1 − PER.
//!
//! The quality is also the probability that the link counts as up at an RF step (soft
//! threshold, RF-006). Every curve parameter is data, labelled generic (RF-029, LEG-002).

use bp_geo::LonLat;
use bp_rf::{Beam, Surface};
use bp_world::Strategy;
use serde::{Deserialize, Serialize};

/// Sum of powers in dBm, in linear power. An empty sum is −∞.
pub fn db_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    10.0 * values.into_iter().map(|v| 10f64.powf(v / 10.0)).sum::<f64>().log10()
}

/// Thermal noise power [dBm] in a bandwidth, with the receiver noise figure.
pub fn noise_dbm(bandwidth_mhz: f64, noise_figure_db: f64) -> f64 {
    -174.0 + 10.0 * (bandwidth_mhz * 1e6).log10() + noise_figure_db
}

fn overlap_mhz(f1: f64, b1: f64, f2: f64, b2: f64) -> f64 {
    bp_world::overlap_mhz(f1, b1, f2, b2)
}

/// One jamming radio as an emitter.
#[derive(Debug, Clone, Copy)]
pub struct Jammer {
    pub at: LonLat,
    pub height_agl_m: f64,
    pub freq_mhz: f64,
    /// Instantaneous jamming bandwidth [MHz].
    pub bandwidth_mhz: f64,
    /// Transmit power plus antenna gain [dBm].
    pub eirp_dbm: f64,
    pub beam: Beam,
    pub strategy: Strategy,
}

impl Jammer {
    /// Fraction of the jammer's power that lands in a receiver band on average (RF-003).
    /// Spot and barrage spread their power evenly over their bandwidth, so a barrage twice the
    /// receiver bandwidth delivers half. A sweep is in band for the share of its span the
    /// receiver occupies (time in band), and then delivers the part of its instantaneous band
    /// that falls inside the receiver.
    pub fn in_band_factor(&self, rx_freq_mhz: f64, rx_bandwidth_mhz: f64) -> f64 {
        let (fj, bj) = (self.freq_mhz, self.bandwidth_mhz);
        match self.strategy {
            Strategy::Sweep { span_mhz } => {
                let time_in_band = overlap_mhz(fj, span_mhz, rx_freq_mhz, rx_bandwidth_mhz) / span_mhz;
                time_in_band * bj.min(rx_bandwidth_mhz) / bj
            }
            Strategy::Spot | Strategy::Barrage => overlap_mhz(fj, bj, rx_freq_mhz, rx_bandwidth_mhz) / bj,
        }
    }
}

/// Total jamming power [dBm] at a receiver (0 dBi antenna) from every in-band jammer, summed in
/// linear power (RF-002, JAM-012). −∞ when nothing is in band.
pub fn jamming_dbm(surf: Surface, jammers: &[Jammer], rx: LonLat, rx_h: f64, freq_mhz: f64, bandwidth_mhz: f64) -> f64 {
    db_sum(jammers.iter().filter_map(|j| {
        let f = j.in_band_factor(freq_mhz, bandwidth_mhz);
        (f > 0.0).then(|| {
            let dx = (rx.lon - j.at.lon) * j.at.lat.to_radians().cos();
            let dy = rx.lat - j.at.lat;
            let bearing = dx.atan2(dy).to_degrees().rem_euclid(360.0);
            let loss = bp_rf::path_loss_db(surf, j.at, j.height_agl_m, rx, rx_h, j.freq_mhz) + bp_rf::pattern_loss_db(j.beam, bearing);
            j.eirp_dbm - loss + 10.0 * f.log10()
        })
    }))
}

/// A rate step of a digital link: its rate and the SINR at which half its packets fail.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RateStep {
    pub rate_kbps: f64,
    pub sinr50_db: f64,
}

/// How a link class degrades (RF-027 to RF-029). Values are generic placeholders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum LinkModel {
    Analog {
        /// FM capture ratio [dB].
        capture_db: f64,
        /// SINR at quality 0.5 [dB].
        sinr50_db: f64,
        /// Logistic width [dB]: quality goes from 0.27 to 0.73 over ±1 width.
        width_db: f64,
    },
    Digital {
        /// Rate steps, slowest (lowest threshold) first.
        steps: Vec<RateStep>,
        /// Width of each packet-error curve [dB]; small means a sharp threshold.
        width_db: f64,
        /// Spreading or hopping gain added to SINR [dB] (RF-004).
        processing_gain_db: f64,
        /// Frame duration [ms], for the latency added by retransmission.
        frame_ms: f64,
    },
}

/// Link state at one RF step.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Quality {
    /// Analog: picture score or probability of correct reception. Digital: 1 − PER.
    pub q: f64,
    pub s_dbm: f64,
    pub j_dbm: f64,
    /// J/S at the receiver [dB] (RF-002).
    pub js_db: f64,
    pub sinr_db: f64,
    /// Digital only: chosen rate step, throughput and added latency (RF-028); 0 for analog.
    pub rate_kbps: f64,
    pub throughput_kbps: f64,
    pub latency_ms: f64,
}

fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

/// Retransmission latency cap [ms], so a dead link reports a finite figure.
const LATENCY_CAP_MS: f64 = 60_000.0;
/// A rate step is usable while its packet error is below this.
const PER_USABLE: f64 = 0.1;

impl LinkModel {
    /// Every invalid parameter, stated. Empty means valid.
    // `!(x > 0.0)` on purpose: it also rejects NaN.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        match self {
            LinkModel::Analog { capture_db, width_db, .. } => {
                if !(*capture_db >= 0.0) {
                    p.push(format!("capture ratio {capture_db} dB must be 0 or more"));
                }
                if !(*width_db > 0.0) {
                    p.push(format!("curve width {width_db} dB must be above 0"));
                }
            }
            LinkModel::Digital { steps, width_db, processing_gain_db, frame_ms } => {
                if steps.is_empty() {
                    p.push("a digital link needs at least one rate step".into());
                }
                if steps.windows(2).any(|w| !(w[1].sinr50_db > w[0].sinr50_db && w[1].rate_kbps > w[0].rate_kbps)) {
                    p.push("rate steps must rise in both rate and SINR threshold".into());
                }
                if steps.iter().any(|s| !(s.rate_kbps > 0.0)) {
                    p.push("every rate step needs a rate above 0".into());
                }
                if !(*width_db > 0.0) {
                    p.push(format!("curve width {width_db} dB must be above 0"));
                }
                if !(*processing_gain_db >= 0.0) {
                    p.push(format!("processing gain {processing_gain_db} dB must be 0 or more"));
                }
                if !(*frame_ms > 0.0) {
                    p.push(format!("frame time {frame_ms} ms must be above 0"));
                }
            }
        }
        p
    }

    /// Link quality from wanted power, total jamming and noise, all at the receiver [dBm].
    pub fn quality(&self, s_dbm: f64, j_dbm: f64, n_dbm: f64) -> Quality {
        let sinr = s_dbm - db_sum([j_dbm, n_dbm]);
        let base = Quality { q: 0.0, s_dbm, j_dbm, js_db: j_dbm - s_dbm, sinr_db: sinr, rate_kbps: 0.0, throughput_kbps: 0.0, latency_ms: 0.0 };
        match self {
            LinkModel::Analog { capture_db, sinr50_db, width_db } => {
                if j_dbm - s_dbm >= *capture_db {
                    return base; // captured by the jammer
                }
                let sinr = if s_dbm - j_dbm >= *capture_db { s_dbm - n_dbm } else { sinr };
                Quality { q: logistic((sinr - sinr50_db) / width_db), sinr_db: sinr, ..base }
            }
            LinkModel::Digital { steps, width_db, processing_gain_db, frame_ms } => {
                let eff = sinr + processing_gain_db;
                let per = |s: &RateStep| 1.0 - logistic((eff - s.sinr50_db) / width_db);
                let step = steps.iter().rev().find(|s| per(s) < PER_USABLE).or(steps.first());
                let Some(step) = step else { return base };
                let per = per(step);
                let latency = if per >= 1.0 - frame_ms / LATENCY_CAP_MS { LATENCY_CAP_MS } else { frame_ms * per / (1.0 - per) };
                Quality { q: 1.0 - per, rate_kbps: step.rate_kbps, throughput_kbps: step.rate_kbps * (1.0 - per), latency_ms: latency, ..base }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bp_rf::fspl_db;
    use bp_terrain::Dem;

    const QUIET: f64 = -300.0;

    /// V-2 (RF-001, RF-002): VHF 60 MHz, wanted 10 W ERP at 10 km, jammer 500 W ERP at 30 km,
    /// free space: J/S = +7.5 dB.
    #[test]
    fn v2_free_space_js() {
        let s = 40.0 - fspl_db(60.0, 10.0);
        let j = 10.0 * (500_000f64).log10() - fspl_db(60.0, 30.0);
        let q = LinkModel::Analog { capture_db: 1.0, sinr50_db: 6.0, width_db: 1.0 }.quality(s, j, QUIET);
        assert!((s + 48.0).abs() < 0.1 && (j + 40.5).abs() < 0.1, "S {s:.2} J {j:.2}");
        assert!((q.js_db - 7.5).abs() < 0.1, "J/S {:.2}", q.js_db);
        assert_eq!(q.q, 0.0, "J/S above the capture ratio captures an analog link");
    }

    /// V-1 (RF-002, Adamy): jammer +50 dBm and 10 dB gain at 30 km; wanted +30 dBm and 3 dB gain;
    /// equal receiver gains; required J/S 10 dB. Burn-through range ≈ 4.2 km (source states 4.5).
    #[test]
    fn v1_burn_through_range() {
        let js = |ds_km: f64| {
            let s = 33.0 - fspl_db(100.0, ds_km);
            let j = 60.0 - fspl_db(100.0, 30.0);
            LinkModel::Digital { steps: vec![RateStep { rate_kbps: 1.0, sinr50_db: 0.0 }], width_db: 0.1, processing_gain_db: 0.0, frame_ms: 1.0 }
                .quality(s, j, QUIET)
                .js_db
        };
        let (mut lo, mut hi) = (0.1, 30.0);
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if js(mid) < 10.0 { lo = mid } else { hi = mid }
        }
        assert!((lo - 4.5).abs() / 4.5 < 0.1 && (lo - 4.24).abs() < 0.02, "burn-through at {lo:.3} km");
    }

    /// V-5 (RF-003): a barrage twice the receiver bandwidth delivers −3 dB; a sweep over ten
    /// times the bandwidth is in band 0.1 of the time.
    #[test]
    fn v5_strategy_factors() {
        let j = |bw: f64, strategy| Jammer { at: LonLat { lon: 0.0, lat: 0.0 }, height_agl_m: 0.0, freq_mhz: 2440.0, bandwidth_mhz: bw, eirp_dbm: 0.0, beam: Beam::Omni, strategy };
        assert!((10.0 * j(20.0, Strategy::Barrage).in_band_factor(2440.0, 10.0).log10() + 3.0103).abs() < 1e-3);
        assert!((j(10.0, Strategy::Sweep { span_mhz: 100.0 }).in_band_factor(2440.0, 10.0) - 0.1).abs() < 1e-12);
        assert_eq!(j(10.0, Strategy::Spot).in_band_factor(5800.0, 20.0), 0.0);
    }

    /// V-11 (JAM-012): two identical co-located jammers raise J by 3 dB over one.
    #[test]
    fn v11_two_jammers_add_3db() {
        let dem = Dem::default();
        let j = Jammer { at: LonLat { lon: 0.0, lat: 51.0 }, height_agl_m: 10.0, freq_mhz: 2440.0, bandwidth_mhz: 20.0, eirp_dbm: 47.0, beam: Beam::Omni, strategy: Strategy::Barrage };
        let rx = LonLat { lon: 0.0, lat: 51.01 };
        let one = jamming_dbm(Surface::terrain(&dem), &[j], rx, 30.0, 2440.0, 20.0);
        let two = jamming_dbm(Surface::terrain(&dem), &[j, j], rx, 30.0, 2440.0, 20.0);
        assert!((two - one - 3.0103).abs() < 1e-6, "{one} {two}");
    }

    /// RF-027: FM capture. Above the capture ratio the jammer is ignored; below it the link is lost.
    #[test]
    fn analog_capture() {
        let m = LinkModel::Analog { capture_db: 3.0, sinr50_db: 8.0, width_db: 1.0 };
        let n = noise_dbm(20.0, 6.0); // ≈ −95 dBm
        assert!(m.quality(-60.0, -64.0, n).q > 0.999, "S 4 dB over J: captured by the wanted signal");
        assert_eq!(m.quality(-60.0, -56.0, n).q, 0.0, "J 4 dB over S: captured by the jammer");
        let mid = m.quality(-60.0, -61.0, n).q;
        assert!(mid > 0.0 && mid < 0.01, "within the capture ratio SINR ≈ 1 dB: {mid}");
    }

    /// RF-028, RF-004: PER falls with SINR along a sharp curve, the link steps down its rate, and
    /// processing gain moves the threshold by its value.
    #[test]
    fn digital_steps_and_processing_gain() {
        let steps = vec![RateStep { rate_kbps: 2000.0, sinr50_db: 2.0 }, RateStep { rate_kbps: 8000.0, sinr50_db: 8.0 }];
        let m = |pg| LinkModel::Digital { steps: steps.clone(), width_db: 0.5, processing_gain_db: pg, frame_ms: 10.0 };
        let n = -100.0;
        let strong = m(0.0).quality(n + 20.0, QUIET, n);
        assert_eq!(strong.rate_kbps, 8000.0);
        assert!(strong.q > 0.999 && strong.latency_ms < 0.01);
        let mid = m(0.0).quality(n + 5.0, QUIET, n);
        assert_eq!(mid.rate_kbps, 2000.0, "steps down");
        let weak = m(0.0).quality(n, QUIET, n);
        assert!(weak.q < 0.05 && weak.latency_ms > 100.0, "{weak:?}");
        assert!((m(15.0).quality(n - 15.0 + 2.0, QUIET, n).q - 0.5).abs() < 1e-9, "15 dB gain moves the 50 % point by 15 dB");
        assert!(m(0.0).problems().is_empty());
    }
}
