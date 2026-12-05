# Physics model and governing equations

**Draft 0.1, 5 Dec 2026.** An audit of System requirements v2.5 for every quantity governed by a physical law. For each one it states the governing equation, which quantities are independent inputs, which are derived and which are constrained, and where the code breaks the rule today. Requirements PHY-001 to PHY-008 make this page binding. Related pages: [Optimisation problems](Optimisation%20problems.md), [Optimisation gaps and questions](Optimisation%20gaps%20and%20questions.md), and the models section of the architecture page (section 5).

## 1. The rule: configuration is constrained by physics

Seb's example: with V = IR, a user must not be able to set V = 10, I = 20 and R = 20, even though V, I and R are each "configurable". Almost everything in Bullet Proof is configurable (node designs, antenna slots, patterns, power, isolation, drone profiles), so the configuration model has to be built from the equations, not from a list of fields.

Every physical quantity in a configuration, a saved design, a template or an imported document is one of three kinds:

| Kind | Meaning | Handling |
| --- | --- | --- |
| **Independent input** | A free parameter of the governing equations (for V = IR: two of V, I, R). | Entered by the user or a file. Checked against its **physical domain** (e.g. 0 < η < 1, frequency inside the antenna's operating range). |
| **Derived** | Determined by the equations from the inputs (for V = IR: the third). | Computed, never entered. Shown read-only. If a file carries it (exports do, INT-013), it is **checked against the computed value within a stated tolerance**, and the document is rejected naming the equation and both values if they disagree. |
| **Constrained input** | An input bounded by a relation with other inputs (e.g. gain consistent with beamwidth; draw within supply). | Entered, then checked against the relation; a violation states the relation, the values and the limit. |

Two further kinds are **not physics** and stay free, but are labelled as such so they are never confused with physical parameters:

- **Preferences and weights:** objective weights, area-of-interest priorities, siting credits for power features, band weights. They express what the planner values.
- **Sensitivities:** deliberately unphysical knobs for "what if" analysis, such as the attenuation slider (VIEW-008). Labelled "user-set sensitivity" on the legend and model card.

**Which quantities are inputs** is a modelling choice, made once per entity below (section 4) and fixed in the schema, so the same design always means the same thing. Where the user would naturally enter a derived quantity (e.g. a datasheet gives gain and beamwidth both), the editor lets them enter it and solves for the input it implies, then shows the consistency check.

**Generic values.** Where Seb has no data (elevation patterns, DC power per slot, isolation, calibration), the defaults are generic values from published sources, labelled generic (LEG-002) with their source, and editable within the physical domain.

## 2. Audit: where the code breaks the rule today

| # | Where | What is wrong | Fix |
| --- | --- | --- | --- |
| A1 | Scenario import (`bp-doc` `to_radio`, `to_node`) | `tx_power_dbm`, `eirp_dbm`, `height_agl_m`, `height_amsl_m` and the Z coordinate are exported as derived values but ignored on import, even when a hand-edited or third-party document makes them disagree with `tx_power_w`, `mount_m` and `mast_m`. A document with 1 W and +40 dBm loads silently as 1 W. | PHY-003: check every derived property on import; reject inconsistent documents naming the equation. |
| A2 | Antenna (`bp-world` `Radio`) | Gain (−10 to 40 dBi) and horizontal beamwidth are independent. An omni with 40 dBi, or a 1° sector with 3 dBi, passes. There is no elevation beamwidth, tilt, operating frequency range or polarisation. | EQ-ANT-1 to EQ-ANT-4: gain derived from beamwidths and antenna efficiency (or checked against them); elevation pattern per ITU-R F.1336. |
| A3 | Antenna | Bandwidth is checked only as ≤ half the centre frequency. Nothing ties the transmitted band to the antenna's or amplifier's operating range. | EQ-JAM-6: band inside the antenna operating range and the amplifier instantaneous bandwidth. |
| A4 | Power (`bp-world` `power_draw`) | One amplifier efficiency per radio, allowed up to 1.0; no idle draw, no duty cycle, no peak versus average; node budget compared with continuous full-power draw only. | EQ-PWR-1 to EQ-PWR-5: per-slot efficiency bounded by amplifier class; peak and average draw; duty cycle by strategy. |
| A5 | Digital link (`bp-sim` `link.rs`) | Processing gain is a free number, and rate steps (rate, SINR threshold) are unbounded by the channel bandwidth. A step of 100 Mbit/s in 1 MHz at 0 dB passes. | EQ-LNK-3: processing gain derived from spread bandwidth and data rate. EQ-LNK-4: each rate step within the Shannon bound. |
| A6 | Receivers (JAM-013, VEH-011) | Requirements list noise figure, sensitivity and required SINR as separate fields for one receiver; with bandwidth they are over-determined. | EQ-LNK-1, EQ-LNK-2: sensitivity derived from bandwidth, noise figure and required SNR. |
| A7 | Vehicles (`bp-sim` `vehicle.rs`) | VEH-007 asks for mass, thrust limit and drag, but the code takes maximum speed, tilt and endurance as independent numbers. Speed, tilt, thrust-to-weight and endurance can contradict each other; endurance does not depend on speed or wind. | EQ-VEH-1 to EQ-VEH-6: kinematic limits and endurance derived from mass, thrust, drag, energy and air density. |
| A8 | Drone links (`bp-sim` `drone.rs`) | Link checks are sign checks only (frequency > 0, bandwidth > 0). | Same receiver and link equations as blue links (EQ-LNK-*). |
| A9 | Siting credits (`bp-opt` `siting.rs`) | Power credits per OSM tag (substation 1.0, building 0.7 and so on) are preferences, not physics, but are not labelled as such. | Label as preferences; physical supply (capacity, cable, voltage drop) comes from EQ-PWR-6 to EQ-PWR-9. |
| A10 | Cable runs (PWR-005) | Maximum cable length is a free setting, independent of current, conductor and allowed voltage drop. | EQ-PWR-7: maximum length derived from the allowed drop. |
| A11 | Layering (new) | Jammers on one band are summed in linear power at a receiver (JAM-012, built), but nothing states that layering is this sum, or that two equal jammers give +3 dB, not "double" in dB. | EQ-JAM-4 defines layering; OPT-022 uses it. |
| A12 | Co-site (new) | Not modelled. | EQ-COS-1 to EQ-COS-4. |

The live coverage maps and the simulation already compute J/S, SINR, free-space and knife-edge loss and the strategy factors from equations (RF-001 to RF-006, V-1 to V-5, V-11). Those are kept; the audit is about the inputs that feed them.

## 3. Equation register

Each equation has an ID used by requirements and tests. "Status" is the state of the code on 5 Dec 2026. Logarithms are base 10. Constants: c = 299 792 458 m/s; k_B = 1.380649 × 10⁻²³ J/K; T₀ = 290 K; g = 9.80665 m/s².

### 3.1 Units and conversions

| ID | Equation | Notes | Status |
| --- | --- | --- | --- |
| EQ-U-1 | P[dBm] = 10 log P[W] + 30 | W is the stored input; dBm derived (A1). | built (export only) |
| EQ-U-2 | x[linear] = 10^(x[dB]/10) | All sums of power are in linear units. | built |
| EQ-U-3 | λ = c / f | | built |
| EQ-U-4 | EIRP[dBm] = P_tx[dBm] − L_feed[dB] + G[dBi] | Derived; never an input. | built (export, without feed loss) |

### 3.2 Propagation (RF-001, RF-021, RF-024, WX)

| ID | Equation | Validity, source | Status |
| --- | --- | --- | --- |
| EQ-P-1 | L_fs = 32.45 + 20 log f[MHz] + 20 log d[km] | far field; the architecture page's 32.44 is the same within 0.01 dB | built |
| EQ-P-2 | L_2ray = 120 + 40 log d[km] − 20 log h_t[m] − 20 log h_r[m] | flat earth, beyond the breakpoint 4 h_t h_r / λ; Warrington 2022 (V-3) | not built |
| EQ-P-3 | Knife edge: ν = h √(2 (d₁+d₂) / (λ d₁ d₂)); J(ν) = 6.9 + 20 log(√((ν−0.1)² + 1) + ν − 0.1) for ν > −0.78, else 0 | ITU-R P.526 | built (single edge) |
| EQ-P-4 | Earth bulge: b = d₁ d₂ / (2 k R_e), k = 4/3, R_e = 6371 km | standard atmosphere | built |
| EQ-P-5 | First Fresnel radius: r₁ = √(λ d₁ d₂ / (d₁ + d₂)) | clearance test | partial |
| EQ-P-6 | Okumura-Hata (V-27 form) | 150 to 1500 MHz, 1 to 20 km, h_b 30 to 200 m; flag outside (RF-021) | not built |
| EQ-P-7 | P.1812 or ITM terrain-aware loss | per ADR-0009 (RF-024) | not built |
| EQ-P-8 | Rain: γ_R = k R^α [dB/km], k, α by frequency and polarisation | ITU-R P.838 (WX-002, V-17) | not built |
| EQ-P-9 | Gas: P.676; vegetation: P.833; clutter: P.2108; building entry: P.2109 | each with its validity range on the model card (WX-005) | not built |
| EQ-P-10 | Excess loss (sensitivity): L_x = γ_x d or L_x = const | VIEW-008; a sensitivity, not physics; adds to EQ-P-8 and EQ-P-9 | not built |

### 3.3 Antennas (JAM-002, RF-030; Q9)

| ID | Equation | Inputs → derived | Status |
| --- | --- | --- | --- |
| EQ-ANT-1 | Directivity from beamwidths: D ≈ 41 253 / (θ_H θ_E) (degrees; ideal beam), or 32 400 / (θ_H θ_E) for practical patterns with sidelobes (Kraus) | θ_H, θ_E → D | not built |
| EQ-ANT-2 | Gain: G = η_a D, with antenna efficiency 0 < η_a ≤ 1 | θ_H, θ_E, η_a → G. If the user enters G (from a datasheet), the editor checks G against η_a D within a stated tolerance (proposed ±2 dB) and states the implied η_a. | not built (A2) |
| EQ-ANT-3 | Generic elevation pattern (ITU-R F.1336): omnidirectional, θ₃ ≈ 107.6 × 10^(−0.1 G₀) degrees; sectoral, elevation beamwidth from G₀ and the azimuth beamwidth; side-lobe floor per the recommendation | G₀ (and φ₃ for sectors) → θ₃ and the pattern. Constants to confirm against F.1336-5 before coding (open item Y1). Labelled generic; user patterns may replace it (JAM-022). | not built |
| EQ-ANT-4 | Gain toward a point: G(φ, ε) = G₀ + A_H(φ − φ_az) + A_E(ε + tilt), with ε the elevation angle to the point and A ≤ 0 the pattern attenuation | gives the zenith null of a vertical omni, which matters for drones close to and above a node | not built (horizontal only) |
| EQ-ANT-5 | Polarisation mismatch: L_pol = −10 log(cos² Δψ) for two linear antennas; 3 dB between linear and circular | input: polarisation per antenna (INT-013 table) | not built |
| EQ-ANT-6 | Operating band: f_lo,ant ≤ f − B/2 and f + B/2 ≤ f_hi,ant | constraint per slot | not built (A3) |

### 3.4 Receivers and links (RF-013, RF-014, RF-027 to RF-029, JAM-013, VEH-011)

| ID | Equation | Inputs → derived | Status |
| --- | --- | --- | --- |
| EQ-LNK-1 | Noise: N[dBm] = −174 + 10 log B[Hz] + NF[dB] (T₀ = 290 K) | B, NF → N | built |
| EQ-LNK-2 | Sensitivity: S_min = N + SNR_req | B, NF, SNR_req → S_min. Sensitivity is derived; if a datasheet gives it, the editor solves for NF (A6). | partial |
| EQ-LNK-3 | Processing gain: spread spectrum G_p = 10 log(B_spread / R_data); frequency hopping against a jammer covering one channel G_p = 10 log(B_hop / B_ch) | B_spread, R_data (or B_hop, B_ch) → G_p (A5) | free input today |
| EQ-LNK-4 | Shannon bound per rate step: R ≤ B log₂(1 + 10^(SINR₅₀/10)) | constraint on every digital rate step (A5) | not checked |
| EQ-LNK-5 | E_b/N₀ = SNR + 10 log(B / R) | links modulation curves stated in E_b/N₀ to the SINR curves | not built |
| EQ-LNK-6 | SINR = S − 10 log(Σ_i 10^(I_i/10) + 10^(N/10)) | architecture section 5 | built |
| EQ-LNK-7 | Analog FM capture: the stronger co-channel signal wins once it exceeds the other by the capture ratio (≥ 0 dB) | RF-027 | built |
| EQ-LNK-8 | Link probability = logistic((margin) / w), w > 0 | RF-006 | built |

### 3.5 Jamming effectiveness and layering (RF-002 to RF-005, JAM-007, JAM-008, JAM-012, OPT-022)

| ID | Equation | Notes | Status |
| --- | --- | --- | --- |
| EQ-JAM-1 | J/S at the victim receiver (architecture section 5, after Adamy) | V-1, V-2 | built |
| EQ-JAM-2 | Barrage in-band factor: 10 log(overlap / B_J) | V-5 | built |
| EQ-JAM-3 | Sweep time-in-band: d = overlap / B_sweep; pulse and gated: duty d; comb: teeth inside the receiver band | V-5 | sweep built; pulse, comb not |
| EQ-JAM-4 | **Layering (Seb, 5 Dec 2026):** in-band jamming power from every jammer on band b at a receiver, summed in linear power: J_b = 10 log Σ_i 10^(J_i,b / 10), each J_i,b after its strategy factor. N equal contributions give J + 10 log N: two give +3 dB (twice the power), four give +6 dB. | Noise-like jamming adds incoherently; coherent addition is not assumed. Effective where J_b − S ≥ (J/S)_req. | built (JAM-012, V-11) |
| EQ-JAM-5 | Follower: effective only if t_detect + t_react < t_dwell; fraction of each dwell jammed = 1 − (t_detect + t_react) / t_dwell | JAM-008; needs a receiver on the node | not built |
| EQ-JAM-6 | Slot feasibility: B_J ≤ amplifier instantaneous bandwidth; the swept or barraged span inside the antenna operating band (EQ-ANT-6) | Any antenna type may run any strategy; these bandwidths, not the antenna type, decide what is feasible (Q7 answer, see the gaps page). | not built |
| EQ-JAM-7 | Burn-through distance: the range at which J/S = (J/S)_req, solved numerically from EQ-JAM-1 with the actual loss model | V-4 | built (in the simulation) |
| EQ-JAM-8 | **Time-to-effect and depth:** t_eff = t_down + t_failsafe + t_response, with t_down from the link model, t_failsafe from FLT-010 and t_response from the drone's response (THR-003). A drone at ground speed v must be under effective jamming from at least d_req = r_standoff + v · t_eff from the target along its approach. | OPT-023 depth objective; open item O8 (whether t_eff comes from the profile or is set per area) | not built |

### 3.6 Co-site interference (JAM-021; Q10, Q11)

| ID | Equation | Notes | Status |
| --- | --- | --- | --- |
| EQ-COS-1 | Spatial isolation, horizontal separation: I_H = 22 + 20 log(d / λ) − (G_t + G_r) [dB], gains toward each other, far field d ≥ 10 λ | ITU-R M.2244 (2011); a quick estimate; nearby objects change it | not built |
| EQ-COS-2 | Spatial isolation, vertical separation (collinear): I_V = 28 + 40 log(d / λ) [dB] | empirical; sources differ on the constant (25 or 28); generic, labelled | not built |
| EQ-COS-3 | Total isolation: I = I_spatial + R_filter(Δf), with filter rejection a function of the frequency offset | inputs: slot spacing and arrangement on the mast, filter rejection curve; isolation is **derived** from them, not entered as a free number. A user may enter a measured isolation per slot pair, which then replaces the derived value and is labelled measured. | not built |
| EQ-COS-4 | Coupled power at a victim slot: P_c = P_tx(f_v) − I, where P_tx(f_v) is the transmitter's emission at the victim frequency (fundamental if in band, else its spurious, harmonic n·f or third-order intermodulation 2f₁ − f₂ level). Conflict if P_c exceeds the victim's blocking or desensitisation level. | constraint in the optimiser and an alert on manual placement (Q10) | not built |

### 3.7 Power (PWR; Q12, Q13, Q16)

| ID | Equation | Inputs → derived | Status |
| --- | --- | --- | --- |
| EQ-PWR-1 | Slot DC draw while transmitting: P_DC,s = P_RF,s / η_s(f) + P_idle,s | P_RF,s, η_s(f), P_idle,s → P_DC,s | partial (one η, no idle) |
| EQ-PWR-2 | Amplifier efficiency bound: 0 < η_s ≤ η_max(class): class A 0.50, class B π/4 ≈ 0.785; class AB between (generic default for wideband GaN to be set from published datasheets, labelled generic) | constraint (A4) | not built |
| EQ-PWR-3 | Duty cycle by strategy: spot, barrage, sweep d = 1 while active; pulse and gated d = set duty; follower d = fraction of time a threat is present × (1 − look-through fraction) | strategy and threat timeline → d | not built |
| EQ-PWR-4 | Node peak draw: P_peak = Σ_s P_DC,s + P_overhead. Node average draw: P_avg = Σ_s (d_s P_RF,s / η_s + P_idle,s) + P_overhead | supply sized on P_peak; endurance on P_avg (default: all jammers transmitting for the whole mission, i.e. P_avg = P_peak, until Q13 is answered; open item O10) | partial |
| EQ-PWR-5 | Heat to dissipate: Q = P_DC − P_RF | reported; thermal limits later | not built |
| EQ-PWR-6 | Battery: E = V_nom · C_Ah; usable E_u = E · DoD · η_conv; endurance t = E_u / P_avg | V_nom, C_Ah, DoD, η_conv → E, t. Energy is derived, never entered alongside voltage and capacity. | not built |
| EQ-PWR-7 | Cable run: R = 2 ρ L / A (loop), I = P / (V · PF), ΔV = I R ≤ ΔV_max (default 5 % of V); loss I² R. Maximum length L_max = ΔV_max A / (2 ρ I). | conductor, voltage, allowed drop → L_max (A10); ρ_Cu = 1.72 × 10⁻⁸ Ω m at 20 °C | not built |
| EQ-PWR-8 | Generator: rating ≥ P_peak / derating; fuel use = SFC(load) · P_avg; endurance = fuel / use | | not built |
| EQ-PWR-9 | Source capacity: Σ over nodes fed by source p of P_peak ≤ Cap_p; three-phase capacity S = √3 V_LL I | Cap_p inferred by building type or line kind where unknown, labelled inferred, editable (PWR-015) | not built |

### 3.8 Geometry and heights (INT-012, JAM-014)

| ID | Equation | Status |
| --- | --- | --- |
| EQ-G-1 | Antenna height above ground: h = mount + mast; mast ≤ platform maximum | built |
| EQ-G-2 | Height above sea level H = terrain + h; ellipsoidal Z = H + N (EGM2008) | built |
| EQ-G-3 | Geodesic distance on WGS84 (Vincenty inverse, RF-023) | built (local frame; error stated) |
| EQ-G-4 | Elevation angle to a target: ε = atan((h_target − h_ant) / d) − d / (2 k R_e) | needed for EQ-ANT-4; not built |

### 3.9 Vehicles (VEH-007, VEH-008, VEH-006; red drones and blue vehicles)

| ID | Equation | Inputs → derived | Status |
| --- | --- | --- | --- |
| EQ-VEH-1 | Air density (ISA, troposphere): ρ(h) = 1.225 (1 − 2.2558 × 10⁻⁵ h)^4.2559 kg/m³ | h → ρ | not built |
| EQ-VEH-2 | Multirotor: thrust-to-weight TWR = T_max / (m g); maximum level-flight tilt θ_max = acos(1 / TWR); horizontal acceleration a = g tan θ | m, T_max → θ_max. A configured tilt above θ_max is rejected. | not built (A7) |
| EQ-VEH-3 | Multirotor top speed: ½ ρ C_D A v² = m g tan θ_max → v_max | m, C_D A, θ_max, ρ → v_max | not built |
| EQ-VEH-4 | Hover and cruise power (momentum theory): P = T^{3/2} / (FM √(2 ρ A_disk)), plus parasite power ½ ρ C_D A v³ in forward flight; endurance t = E_u / P | m, A_disk, FM, E_u → P, t. Endurance falls with wind and payload (VEH-006, WX-004). | not built |
| EQ-VEH-5 | Fixed-wing stall: V_s = √(2 m g / (ρ S C_L,max)); in a turn V_s √n with load factor n = 1 / cos φ, so cos φ_max ≥ (V_s / V)²; turn radius R = V² / (g tan φ) | m, S, C_L,max, ρ → V_s, φ_max | turn radius built, stall a free input today |
| EQ-VEH-6 | Range = ground speed × endurance; ground velocity = air velocity + wind | derived | partial |

### 3.10 Statistics (SIM-004)

| ID | Equation | Status |
| --- | --- | --- |
| EQ-S-1 | Wilson 95 % interval for P(protect) | built |
| EQ-S-2 | Standard error of a proportion √(p (1 − p) / n), used to set trials per candidate (P5 in the problems page) | not built |

## 4. Inputs and derived quantities per entity

| Entity | Independent inputs | Derived (computed, read-only) | Cross-checks |
| --- | --- | --- | --- |
| **Antenna slot design** (JAM-017) | type (omni, sector, directional), operating band f_lo to f_hi, θ_H, θ_E, antenna efficiency η_a (or G with η_a solved), tilt, polarisation, amplifier class, η_s(f), instantaneous bandwidth, P_RF,max, P_idle, receiver (if any): NF, blocking level, filter rejection curve | G, elevation pattern (if generic), EIRP, P_DC, sensitivity | EQ-ANT-2, EQ-ANT-6, EQ-PWR-2, EQ-JAM-6 |
| **Slot setting in a node** | band and bandwidth, strategy, P_RF ≤ P_RF,max, azimuth (fixed bearing, JAM-020) | J at each point, duty cycle | EQ-JAM-6, EQ-COS-4 |
| **Node design** (JAM-017) | platform, maximum mast, slot list, slot spacing and arrangement on the mast, overhead draw | P_peak, P_avg, isolation per slot pair, heat | EQ-PWR-4, EQ-COS-3 |
| **Placed node** | position, mast height, design reference, supply | mount (from the building), heights, Z | EQ-G-1, EQ-G-2, EQ-PWR-9 |
| **Power source** | kind, location or geometry, voltage, capacity (or inferred from kind), has-power flag (PWR-013), availability | capacity remaining | EQ-PWR-9 |
| **Battery, generator** | V_nom, C_Ah, DoD, η_conv; rating, derating, SFC curve, fuel | E, endurance | EQ-PWR-6, EQ-PWR-8 |
| **Cable run** | conductor area and material, voltage, allowed drop | L_max, loss | EQ-PWR-7 |
| **Receiver and link** (blue, red) | B, NF, modulation and coding (rate steps), spreading bandwidth or hop set | N, sensitivity, G_p | EQ-LNK-1 to EQ-LNK-4 |
| **Multirotor** | m, T_max, C_D A, A_disk, FM, battery | θ_max, v_max, hover power, endurance | EQ-VEH-1 to EQ-VEH-4 |
| **Fixed-wing** | m, S, C_L,max, C_D model, propulsive power, battery or fuel | V_s, φ_max, endurance, range | EQ-VEH-5, EQ-VEH-6 |
| **Band plan** (THR-020) | named frequency ranges | band weights from the threat mix (preference, editable) | ranges inside 1 MHz to 100 GHz, non-empty |

## 5. Where it is implemented

One module holds the equations (proposed: a pure crate `bp-phys`, no I/O), used by the editors, the document import, the propagation engine, the optimiser and the simulation, so a value is computed one way everywhere (architecture A38). Quantities carry their unit in their type (dB, dBm, W, Hz, m) so a dB value cannot be added to a W value by mistake (PHY-005). The model card lists the equations each result used (A7).

## 6. Verification

New oracle tests (requirements section 23): V-47 derived-value check on import; V-48 gain and beamwidth; V-49 layering across nodes; V-50 co-site isolation; V-51 peak and average draw; V-52 cable voltage drop; V-53 Shannon bound; V-54 depth along an approach; V-55 multirotor limits.

## Sources

- Kraus, J. D., *Antennas* (2nd ed., McGraw-Hill, 1988): directivity from beamwidths. Standard textbook result; not re-checked here.
- ITU-R F.1336 ([F.1336-5, 2019](https://www.itu.int/dms_pubrec/itu-r/rec/f/R-REC-F.1336-5-201901-I!!PDF-E.pdf)): reference patterns of omnidirectional and sectoral antennas, 400 MHz to about 70 GHz. Constants to be confirmed against the PDF (open item Y1).
- ITU-R M.2244 ([2011](https://www.itu.int/dms_pub/itu-r/opb/rep/R-REP-M.2244-2011-PDF-E.pdf)): antenna isolation between co-located antennas.
- ITU-R P.526 (diffraction), P.838 (rain), P.676 (gases), P.833 (vegetation), P.2108 (clutter), P.2109 (building entry): cited by name, not re-checked.
- Adamy, JED 1996, and Warrington, JED 2022: J/S and two-ray loss (requirements section 2).
