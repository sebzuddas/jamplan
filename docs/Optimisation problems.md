# Optimisation problems

**Draft 0.3, 5 Dec 2026.** The optimisation problems in Bullet Proof, each stated on its own: purpose, decision variables, parameters, objectives, constraints, uncertainty, the fidelity its evaluation needs, and the solver families that suit its structure. The solver is chosen from the statement, not the other way round. Requirement IDs refer to System requirements v2.5; EQ-* to [Physics model and governing equations](Physics%20model%20and%20governing%20equations.md); Seb's answers to [Optimisation gaps and questions](Optimisation%20gaps%20and%20questions.md) are folded in (v0.2), and the second round on alternatives, inventory and node design (v0.3, section 6a). This page is the statement open item O6 asked for; what O6 still leaves open is in section 11.

## 1. How the problems fit together

| # | Problem | Decides | Main requirements | Structure |
| --- | --- | --- | --- | --- |
| P1 | Node siting | where nodes go, which design each is, and how many | OPT-001, OPT-011, OPT-014 to OPT-016, OPT-026, OPT-031, OPT-035 | coverage facility location with design assignment |
| P2 | Pointing | fixed azimuth and downtilt of each directional slot | JAM-020, OPT-027 | continuous, per node |
| P3 | Power supply | which source feeds each node | PWR-004 to PWR-006, PWR-010 to PWR-017, OPT-020 | capacitated assignment |
| **P4** | **Joint layout: P1 + P2 + P3 with per-band layering** | all of the above, together | OPT-022 to OPT-028, OPT-002, OPT-003, OPT-021 | mixed-integer, nonlinear in position |
| P5 | Robust layout | P4 across a scenario ensemble | OPT-010, OPT-012 | stochastic or robust optimisation |
| P6 | Red best response | the attack that defeats a given layout | THR-012, THR-014, RL-006 | search over attacks; RL later |
| P7 | Runtime control | which slots transmit during a wave | MIS-004, RL-005 | sequential decision; scheduling or RL |
| P8 | Comms network | relays, links, redundancy, channels | RF-019, RF-020 | network design |
| P9 | Deployment | order and timing of setting nodes up | JAM-016, MIS-008 | scheduling |
| P10 | Node design | slot count, functions, roles, slot mix, bands, strategies, power of a node design | JAM-011, OPT-029 (later), JAM-017 to JAM-022, section 14b | combinatorial design under co-site and power limits; optimisation or RL |

**What Seb's answers fixed (5 Dec 2026).**
- **Placement is configuration-aware** (OPT-026): the planner chooses node designs (P10 is later), and the optimiser places nodes *of those designs*, choosing where each one's slotted equipment does most good. Bands and strategies come with the design; at placement time only position, mast height, fixed bearings and supply are free.
- **Layering is summed jamming power** over each area of interest and along the approaches (D23).
- **Power is a weighted trade** with layering, and concentrating nodes on one building or supply is penalised (D24).
- **Directional slots hold a fixed bearing** (D25).
- **Co-site interference constrains** configurations and is flagged on manual placement (JAM-021, OPT-028).
- **Survivability is later** (D28).

**Second round (Seb, 5 Dec 2026; section 6a).**
- **The optimiser is a decision aid** (D30, OPT-030): it proposes several layouts and explains each; the planner decides, edits and rescores.
- **"N" means any user-set number** (D31): a user-set number of alternative layouts is returned, distinct in node designs and locations, power draw and per-band coverage (OPT-033); per-node alternative sites as a Should (OPT-034).
- **Design inventory and budget** (D32): designs ticked per run, exact or maximum counts per design, and a budget type chosen by the planner (node count, cost or peak power) within which the optimiser picks the mix (OPT-031, OPT-032). Designs are assigned to sites jointly (OPT-035).
- **Node design** stays in scope as P10 (JAM-011, OPT-029), bounded by the physics (section 14b, D33).

P4 is the core problem. P1 to P3 are its sub-problems, each solvable on its own when the others are fixed. P5 and P6 wrap P4 against uncertainty and an adaptive attacker. P7 to P9 come after a layout exists; P10 sits before it.

## 2. Common notation

**Sets**
- *I*: candidate node positions (a candidate-site set, or continuous positions inside the allowed region, OPT-014).
- *D*: node designs to place, each with its slots *S_d* (bands, strategies, powers fixed by the design).
- *B*: bands of the band plan (THR-020).
- *J*: demand points: reception points over each area of interest (OPT-016).
- *R*: approach routes, from each threat bearing or launch site to the target (OPT-023), each sampled as points along its length.
- *Π*: power sources: existing infrastructure, generators and batteries (PWR-010).
- *G*: buildings (for the diversity term).
- *Ξ*: scenarios (threat mix, launch sites, weather or attenuation, node or source loss), with probabilities *p(ξ)* (OPT-012).

**Parameters**
- *w_j*: weight of point *j*, from its area of interest's priority (OPT-019).
- *π_b*: weight of band *b*, derived from the threat mix with per-area overrides (THR-021).
- *S_jb*: the threat links' wanted-signal power at a drone receiver at *j* on band *b*, over the drone altitude and operator distance distribution.
- *(J/S)_req,b*: required J/S of the threat links on band *b* (RF-002 to RF-004, T5).
- *J_req,jb = S_jb + (J/S)_req,b + M_b*: the jamming level required at *j* on band *b*, with *M_b* ≥ 0 a layering margin set by the planner (dB above bare effectiveness).
- *c_ip*: cost of feeding a node at *i* from source *p* (PWR-011, PWR-012).
- *Cap_p*: capacity of source *p* (PWR-015; inferred where unknown).
- *P_peak,d, P_avg,d*: peak and average draw of design *d* (EQ-PWR-4).
- *t_eff*: time-to-effect of a drone (EQ-JAM-8; source open, O8).

**Decision variables**
- *y_id* ∈ {0, 1}: a node of design *d* at *i* (or continuous position *x_k* with an on or off flag per node, as the PSO encodes, OPT-014).
- *h_i*: mast height (≤ the design's maximum; the mount comes from the building under *i*).
- *θ_is, φ_is*: fixed azimuth and downtilt of directional slot *s* (P2).
- *u_ip* ∈ {0, 1}: node at *i* fed from source *p*.

**Jamming power.** *p_ijb*: the in-band jamming power, in **linear units** (mW), that a node at *i* delivers on band *b* at point *j*, from all of its slots on *b*, after strategy factors (EQ-JAM-2, EQ-JAM-3), pattern and pointing including the elevation pattern (EQ-ANT-4) and path loss. This is where the model needs its highest fidelity.

**Layering** (EQ-JAM-4): the summed power on band *b* at *j*:

  P_jb = Σ_i Σ_d p_ijb · y_id,  J_jb = 10 log P_jb [dBm]

Two equal contributions give +3 dB, four give +6 dB. Because the sum is in linear power, **P_jb is linear in the siting variables y** when *p_ijb* is precomputed per candidate site, height and bearing. This keeps the candidate-site version of P4 a mixed-integer *linear* program.

## 3. P1. Node siting

**Purpose.** Choose where nodes of the given designs go, and how many.

**Decision variables.** *y_id*, or continuous positions with on or off flags; *h_i*.

**Objectives.** Layering (P4 objective 1); node count (K − M) / K (OPT-015).

**Constraints.** Inside the allowed region and outside exclusion zones; minimum separation; at most one node per site (or a site capacity, such as two on a large roof); the design inventory and budget of section 6a (OPT-031, OPT-032); *h_i* within the design's maximum mast (OPT-001, JAM-014).

**Structure.** On a candidate-site set with precomputed *p_ijb* this is a weighted covering problem: maximise covered weight subject to Σ_i p_ijb y_i ≥ P_req,jb · z_jb, with *z_jb* ∈ {0, 1} marking (j, b) as covered. That is a multi-coverage generalisation of the maximal covering location problem in the backup-coverage family (Hogan and ReVelle 1986), with exact solvers (OPT-011, open item O5). With continuous positions it is non-convex, and the PSO of OPT-014 (see [EW-optimal-placement-PSO.pdf](EW-optimal-placement-PSO.pdf)) applies. Propagation per candidate site, band, height and bearing is cached (RF-018, A24).

## 4. P2. Pointing

**Purpose.** For fixed positions, choose each directional slot's fixed azimuth and downtilt (JAM-020, OPT-027).

**Objectives.** Layering and depth (P4), fratricide on blue receivers (AST-003).

**Constraints.** Tilt within the slot's mechanical range. **Co-site** (JAM-021, EQ-COS-4): turning one antenna toward another changes the gain between them, so the co-site check is repeated whenever bearings change.

**Structure.** Few continuous variables per node; local search or a fine grid of bearings, after siting. In the candidate-site formulation bearings are discretised (for example every 15°) and treated as part of the site choice.

**Design-time configuration (P10, later).** Choosing bands, strategies and powers per slot is no longer a placement-time decision: it belongs to the node design (OPT-026). When P10 is built it is a discrete assignment (slots to bands and strategies) under co-site pair constraints (EQ-COS-4), amplifier and antenna bandwidth limits (EQ-JAM-6) and the power budget (EQ-PWR-4), searched by enumeration for small designs or by optimisation or RL (JAM-011, OPT-029), always within section 14b. See section 6a.4.

## 5. P3. Power supply

**Purpose.** For fixed nodes, choose each node's supply.

**Decision variables.** *u_ip*; generator and battery sizes.

**Objective.** Total supply cost Σ_i Σ_p c_ip · u_ip (PWR-011), existing infrastructure cheapest by default (O7).

**Constraints.**
- Each placed node fed by exactly one source: Σ_p u_ip = Σ_d y_id (PWR-004).
- Capacity on peak draw: Σ_i P_peak,i · u_ip ≤ Cap_p (PWR-015, EQ-PWR-9).
- Cable run within the length derived from the allowed voltage drop (PWR-017, EQ-PWR-7); transmission lines only through a substation or transformer (PWR-010).
- Endurance on average draw (under the duty-cycle assumption, O10) at least the mission duration (PWR-016, EQ-PWR-6, EQ-PWR-8).
- Only buildings flagged as having power (set by hand or inferred, PWR-013, PWR-014) are building sources.

**Structure.** Capacitated assignment; with generator placement, capacitated facility location. Exact solvers handle realistic sizes. PWR-012 (cheapest feasible supply per candidate position) is its single-node relaxation, which P1 already uses as a price.

## 6. P4. Joint layout with per-band layering (the core problem)

**Purpose.** Place nodes of the given designs, with heights, bearings and supplies, so each area of interest has the required jamming power on the bands the threats use, and each approach is under effective jamming early enough, while existing power is used where it pays and nodes are not concentrated on one building or supply.

**Objective 1, layering over areas** (OPT-022). Each point and band earns credit in proportion to the share of the required jamming power it receives, capped at 1, so layers spread over every point instead of stacking where they are cheap:

  F_layer = Σ_j w_j Σ_b π_b · min(1, P_jb / P_req,jb),  P_req,jb = 10^(J_req,jb / 10)

The credit is linear in power, matching Seb's view that two equal jammers give twice the effect: a point at half the required power (−3 dB) earns 0.5. It also makes F_layer **monotone submodular** in the set of placed nodes (each term is a capped sum of non-negative contributions), which is what gives greedy placement its guarantee (section 6a.2). A hard threshold (credit only once J_jb ≥ J_req,jb) is not submodular: two weak jammers can together cross a threshold neither crosses alone. That threshold form remains available for reporting (share of points that meet the requirement) and in the exact form, where the cap becomes the binary *z_jb* with the linear covering constraint of P1.

**Objective 2, depth along approaches** (OPT-023). For each route *r* and band *b*, *T_rb* is the time a drone at ground speed *v* spends under effective jamming (J ≥ J_req) before the standoff, counted only over the part of the route at least r_standoff + v · t_eff out (EQ-JAM-8):

  F_depth = Σ_r Σ_b π_b · clamp(T_rb / t_eff,b, 0, 1)

**Objective 3, power** (OPT-024). F_power = Σ_i Σ_p c_ip · u_ip.

**Objective 4, diversity** (OPT-025). Penalise extra nodes sharing a building or a source:

  F_div = Σ_g max(0, n_g − 1) + Σ_p max(0, n_p − 1)

with *n_g* and *n_p* the nodes on building *g* and on source *p*.

**Combination: a weighted trade** (D24, OPT-024):

  maximise a₁ F_layer + a₂ F_depth − a₃ F_power − a₄ F_div + a₅ (K − M)/K

where the last term rewards using fewer of the K nodes allowed (OPT-015), with weights set by the planner (defaults open, O6). A sweep over the weights gives a Pareto set (OPT-018), and NSGA-II returns it directly (OPT-003). Seb ruled out a strict priority of power over layering.

**Constraints.** Those of P1 to P3, plus co-site validity of every configuration (OPT-028, EQ-COS-4) and physical validity of every design (PHY-004).

**Structure.** Mixed-integer; nonlinear in continuous position and bearing (through path loss and patterns), but linear in the siting variables once *p_ijb* is precomputed. Workable approaches, in order of cost:
1. **Candidate sites with precomputed power.** A candidate-site set (roofs, powered buildings, high ground, user sites) and a few heights and bearings; precompute *p_ijb* per (site, height, bearing, design) and the route samples; solve P4 as a mixed-integer linear program (weighted multi-coverage with capacitated supply and a diversity term). Exact at moderate size (OPT-011, O5).
2. **Decomposition.** Siting and supply (P1 + P3) in a master problem, pointing (P2) per node in sub-problems. Benders-type decompositions are the current state of the art for backup covering problems (Fadda et al. 2026).
3. **Continuous refinement.** Seed PSO or NSGA-II from the exact solution, with continuous positions and bearings and the same objectives (OPT-018).
4. **Validation by simulation.** Re-run the best layouts in the Monte Carlo simulation (section 9), because static jamming power is only a proxy for P(protect) (SIM-009).

## 6a. Design inventory, budget, alternatives and node design

Seb's second round (5 Dec 2026). The optimiser is a **decision aid** (D30, OPT-030): its output is a set of explained proposals, not one answer applied to the map.

### 6a.1 Design inventory and budget (OPT-031, OPT-032)

For each run the planner builds an inventory from the saved node designs *D*:
- **Tick** which designs may be used; unticked designs are absent from the problem.
- For each ticked design *d*, optionally an **exact count** *e_d* or a **maximum count** *m_d*.
- A **budget** of the type the planner chooses, applying to the whole layout: total node count *B_n*, total cost *B_c* (design cost *c_d*, JAM-017, plus supply cost, PWR-011) or total peak draw *B_P*. Each layout reports its use of all three, whichever is chosen.

Constraints, with *Y_d* = Σ_i y_id the number of nodes of design *d*:
- Y_d = e_d where an exact count is set; Y_d ≤ m_d where a maximum is set; Y_d = 0 for unticked designs.
- Σ_d y_id ≤ 1 per site *i* (or the site's capacity).
- Budget, one of: Σ_d Y_d ≤ B_n; Σ_d c_d Y_d + Σ_i Σ_p c_ip u_ip ≤ B_c; Σ_d P_peak,d Y_d ≤ B_P.

Locked nodes (OPT-007) enter as fixed *y_id* = 1 and count against the inventory and budget.

### 6a.2 Joint assignment of designs to sites (OPT-035)

Each design has its own jamming footprint *p_ijb*: an omni barrage node and a directional spot node put different power on different bands in different directions. A site's value therefore depends on the design placed there, and on what the other nodes already provide on each band. Two consequences:
- **Placing each design at its own best site independently is wrong.** A second node on a band that is already covered adds little; a node on an uncovered band adds a lot. Sites and designs are chosen together.
- **Complementarity.** With the capped linear credit of P4 (objective 1), the layering objective is monotone submodular. Greedy placement, adding at each step the (site, design) pair with the largest gain, is then within a constant factor of the optimum: 1 − 1/e ≈ 0.63 under a node count alone (Nemhauser, Wolsey and Fisher 1978), and 1/(p + 1) under p matroid constraints such as per-design maxima plus one node per site (1/3; Fisher, Nemhauser and Wolsey 1978). Power cost and the diversity penalty break monotonicity, so greedy is used as a seed and for ranking, not as the final answer. Greedy's order is also a natural deployment priority (P9).

In the candidate-site form, the design index adds columns to the mixed-integer linear program; the structure is unchanged. In the PSO, each particle carries a design per node, drawn from the inventory (OPT-014 as amended).

### 6a.3 Alternatives (OPT-033, OPT-034)

The planner knows things the model does not (access, ownership, security, what is on the roof), so the optimiser returns a **user-set number of alternative layouts**, ranked by score, each with its gap to the best.

**Distinct (D31).** Two layouts are distinct if, after matching their nodes (a minimum-cost assignment on distance, with a penalty for a design mismatch), at least one of:
- a node is of a different design, or has moved more than δ_pos;
- total power draw (peak, and average) differs by more than δ_P;
- coverage on some band differs by more than δ_cov of the points (where the share of points meeting J_req,jb differs).

Defaults (O12): δ_pos = 100 m, δ_P = 10 %, δ_cov = 5 % of points; at most 10 % below the best score; 5 alternatives.

**Methods.**
- Exact form: solve, then add a cut excluding everything within the distinctness thresholds of each solution found, and solve again ("k-best with no-good cuts").
- PSO: niching (sub-swarms kept apart by the distinctness test), keeping an archive of distinct good layouts.
- NSGA-II: filter its archive by the distinctness test; the Pareto set (OPT-003) is a different thing: it holds trade-offs between objectives, whereas alternatives are near-equal on the same objectives.

**Per-node alternatives (OPT-034, Should).** For a chosen layout, for each node, rank a user-set number of other sites with the rest fixed, with the score change of each; and, for any design, a map of the marginal gain of adding one more node of that design at each candidate site. Both are marginal evaluations on cached *p_ijb*, cheap enough to be interactive.

**What each proposal shows (OPT-030).** Score on every objective and the gap to the best; each node's design, site, supply, peak and average draw and contribution per band; budget use of all three types; what it gives up against the planner's baseline (OPT-006). The planner can edit, rescore (as amber markers can be dragged today), lock nodes and re-optimise the rest.

### 6a.4 Node design in the loop (P10)

Three levels, each bounded by section 14b (D33):
1. **Fixed designs and counts:** the inventory with exact counts. Placement only (P1 to P4). In scope now.
2. **Selection from the inventory:** ticked designs with maxima or no counts, within the budget: the optimiser chooses the mix (6a.1, 6a.2). In scope now (OPT-031, OPT-032).
3. **Design synthesis** (JAM-011, OPT-029, later): search over slot count, function, role, band and strategy per slot. This is bilevel: an outer search over designs, scored by an inner placement (level 2) over the scenario ensemble (P5), because a design is only good relative to where it can be placed and what it faces. The inner placement is expensive, so the outer search uses a cheap inner (greedy on cached power) and re-scores the best designs with the full inner. Every candidate design must pass PHY-001 to PHY-004 and the co-site rule (JAM-021) before it is scored. RL fits as the outer search: building a design is a sequence of slot choices, with the placed layout's score as the reward. A synthesised design is saved like any other (JAM-017) for the planner to review.

## 7. P5. Robust layout

**Purpose.** P4 across a scenario ensemble Ξ: threat mix and launch sites (which change the bands, weights and approach routes), weather or attenuation (VIEW-008, WX-002), and node or source loss (PWR-008), so the layout does not overfit one threat set (OPT-010). A fixed bearing (D25) makes this matter more: a bearing chosen for one approach misses others.

**Objective, one of:**
- Expected value: E_ξ[F(layout, ξ)].
- Worst case: min_ξ F(layout, ξ).
- CVaR_α: the mean over the worst α fraction of scenarios; between the two; α is a user setting.

**Loss scenarios.** "Any one node lost" or "any one source lost" (N−1) complements the diversity term: diversity discourages concentration, N−1 measures its effect.

**Structure.** Each candidate is evaluated on every scenario. Use common random numbers (the same seeds for every candidate) so differences between candidates are not noise, and add trials only to the leading candidates (racing; EQ-S-2 sets trials from the standard error). In the candidate-site form the expected-value version stays a mixed-integer linear program (one copy of the coverage constraints per scenario).

## 8. P6. Red best response

**Purpose.** For a given layout, find the attack it handles worst: drone mix, launch sites, bearings, timing and routes, within a red budget (RL-006). Alternating P5 (blue) and P6 (red) gives a layout robust to an adapting attacker (double oracle).

**Structure.** First, enumeration over a finite menu of attacks (launch sites × mixes × bearings), scored by simulation. Later, a learned red policy (section 21 of the requirements, PufferLib), which needs a step-wise simulation interface (RL-001 to RL-003). Dual-use limits apply (architecture section 9; risk R14).

## 9. Evaluation fidelity

| Tier | What it computes | Cost | Used by |
| --- | --- | --- | --- |
| Static jamming power | *p_ijb* and J_jb per point and band | cached lookups | P1 to P4 search |
| Route depth | time under effective jamming along approach routes | per route, cheap | P4 depth objective |
| Monte Carlo simulation | P(protect), drones leaked, residual (THR-015), with failsafes and reactive routing | about 360 trials/s per core (measured 4 Dec 2026) | validation of the best layouts, P5, P6 |

**Where fidelity matters most.** Every tier rests on *p_ijb*, the jamming power reaching a drone receiver on each band. It needs:
- elevation patterns and downtilt (JAM-022, RF-031), because a drone near and above a node sits in an omni's null;
- the threat link's margin to its operator (burn-through, RF-005);
- the drone altitude distribution;
- terrain diffraction and low-altitude clutter (RF-024, MAP-007);
- the strategy factors (EQ-JAM-2, EQ-JAM-3);
- calibration against measured data once it exists (RF-032, M1).

All of these are equations in the register; their inputs are physically constrained (PHY), so an optimised layout cannot exploit an impossible configuration (for example a 40 dBi omni).

**Search objectives.** P(protect) is 0 whenever any drone leaks, so it is flat across most layouts and a poor objective for search. Searches use the smooth measures above (layering, depth, mean drones leaked) and keep P(protect) for reporting.

## 10. P7 to P10 (stated briefly; formulated later)

- **P7. Runtime control.** Given a layout, decide per time step which slots transmit (bearings stay fixed, D25), to deny the drones present while limiting fratricide, power and, later, exposure (D28). Sequential, under partial observation (what node receivers detect, RF-012). Scheduling heuristics first, RL later (RL-005, RL-010).
- **P8. Comms network.** Relay positions and links so each blue asset reaches the command post with redundancy k (RF-019), with channel assignment avoiding co-channel and adjacent-channel interference (RF-020) and interference from blue jammers (AST-003). Network design with connectivity constraints.
- **P9. Deployment.** Order and timing of setting nodes up from setup times and transport (JAM-016, MIS-008), so the layers that matter most come up first. Scheduling.
- **P10. Node design.** See section 6a.4; JAM-011 and OPT-029, later, within section 14b.

## 11. Open points

| Item | Question | Proposed default | Blocks |
| --- | --- | --- | --- |
| O6 (rest) | Default weights a₁ to a₅; layering margin M_b per band | a₁ = a₂ = 0.4, a₃ = a₄ = 0.1, node count 0 for planning (proposal); M_b = 3 dB (equivalent to a second equal jammer) | P4 defaults |
| O12 | Distinctness thresholds and number of alternatives | δ_pos 100 m, δ_P 10 %, δ_cov 5 % of points, gap 10 %, 5 alternatives | 6a.3 |
| O8 | Source of time-to-effect | from each drone profile, with a per-area override | depth objective |
| O9 | Band switching during a mission | no: band fixed per run | P7 |
| O10 | Duty-cycle assumption for endurance | every jammer transmitting for the whole mission | P3 endurance |
| O11 | Format of measured RF data | CSV and GeoJSON points; ADR | calibration |
| Y1 | Reference pattern and isolation constants | per the physics page, labelled generic | *p_ijb*, co-site |
| T5 | Required J/S per link class | 0 dB unspread digital, about 10 dB analog, plus processing gain (existing open item) | J_req |

## References

- Nemhauser, G. L., Wolsey, L. A. and Fisher, M. L. (1978), An analysis of approximations for maximizing submodular set functions I, Mathematical Programming 14, 265 to 294. Fisher, M. L., Nemhauser, G. L. and Wolsey, L. A. (1978), part II, Mathematical Programming Study 8, 73 to 87. Standard results; not re-checked here.

- Hogan, K. and ReVelle, C. (1986), [Concepts and Applications of Backup Coverage](https://pubsonline.informs.org/doi/fpi/10.1287/mnsc.32.11.1434), Management Science 32(11), 1434 to 1444.
- Fadda, E., Ljubić, I. and Manerba, D. (2026), [A tailored branch-and-Benders-cut approach for backup covering problems](https://iris.polito.it/retrieve/15c719be-8682-499f-a134-b331524b5739/2026_A-tailored-branch-and-benders-cut-approach-for-backup-covering-problems%20-%20Fadda%20et%20al_JoC.pdf), INFORMS Journal on Computing.
- [EW-optimal-placement-PSO.pdf](EW-optimal-placement-PSO.pdf): the PSO placement formulation behind OPT-014 to OPT-016.
