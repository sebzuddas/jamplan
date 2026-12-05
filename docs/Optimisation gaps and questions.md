# Optimisation gaps and questions

**Draft 0.3, 5 Dec 2026.** Open points for the RF node placement problem, found by checking what Seb described (four specialised antennas per node, band and jamming strategy per antenna, power needs per node, and two placement priorities: existing power and layering on the right bands over each area of interest) against System requirements v2.4, the code, and published sources. **v0.2:** Seb's answers of 5 Dec 2026 are recorded under each gap, with the resulting requirements (System requirements v2.5) and what is still open. The problems are stated in [Optimisation problems](Optimisation%20problems.md); the governing equations in [Physics model and governing equations](Physics%20model%20and%20governing%20equations.md).

**Cross-cutting answer (Seb, 5 Dec 2026).** Much of what follows is to be configurable. Configurations must be **constrained by physics, not by data fields**: with V = IR, a user must not be able to set V = 10, I = 20, R = 20. This became decision D26 and section 14b (PHY-001 to PHY-008) of the requirements, backed by the equation register.

## Status at a glance

| Gap | Topic | Status | Requirements |
| --- | --- | --- | --- |
| G1 | What a layer is | **answered**; time-to-effect source open (O8) | OPT-022, OPT-023, D23 |
| G2 | Bands and threats | **answered** | THR-020, THR-021, D29 |
| G3 | Slots and node designs | **answered**; in-mission band switching open (O9) | JAM-001, JAM-017, JAM-018, D27 |
| G4 | Strategy and antenna type | **researched** (below) | JAM-019 |
| G5 | Pointing | **answered**: fixed bearing | JAM-020, OPT-027, D25 |
| G6 | Elevation patterns | **answered**: generic, labelled, configurable | JAM-022, RF-031 |
| G7 | Co-site interference | **answered**: constrains and alerts | JAM-021, OPT-028 |
| G8 | Power by strategy | **answered**: calculated, configurable; duty-cycle default open (O10) | JAM-018, PWR-001, PWR-016 |
| G9 | Power against layering | **answered**: weighted trade, diversity | OPT-024, OPT-025, OPT-026, D24 |
| G10 | Existing power data | **answered**: inferred, editable by hand and by area | PWR-013 to PWR-015 |
| G11 | Survivability | **answered**: later | D28 |
| G12 | Calibration data | **answered**: none; configurable and importable; format open (O11) | RF-032, M1 |
| G13 | Several placements, not one | **answered**: user-set number of distinct alternatives; thresholds open (O12) | OPT-030, OPT-033, OPT-034, D30, D31 |
| G14 | Different designs, different best places | **answered**: joint assignment | OPT-035 |
| G15 | Which designs, how many, what budget | **answered**: tickbox, exact or maximum counts, budget type chosen | OPT-031, OPT-032, D32 |
| G16 | Node design inside the optimisation | **answered**: in scope, bounded by 14b; synthesis later | JAM-011, OPT-029, D33 |

## What the requirements said before v2.5

- **Nodes and antennas.** JAM-001: a node carries N antennas (default 4, minimum 1, cap configurable). JAM-002 and JAM-003: each antenna is configured on its own (function, omni, sector or directional, gain, band, bandwidth, power range, beamwidths, azimuth and tilt, one jamming strategy at a time). JAM-005: per-node power budget. JAM-011: number of antennas and their functions and roles can be optimiser variables.
- **Power.** PWR-001: draw comes from radiated power, one amplifier efficiency per antenna and node overhead. PWR-010 to PWR-012: existing infrastructure is preferred over generators and batteries through cost. OPT-020: the PSO prices each node at its cheapest feasible supply.
- **Areas of interest.** OPT-016 and OPT-019: coverage is a weighted fraction of reception points that meet a threshold.
- **Open item O6** (full placement problem formulation) waited on Seb's workings.

**What the code has (5 Dec 2026).** Three generic jammer archetypes (`crates/bp-world/src/archetypes.rs`): a 4-band omni mast, a directional 2.4/5.8 GHz vehicle node (three sectors and a spare slot), and a portable node. Strategies are spot, barrage and sweep only. Patterns are omni or a horizontal sector beamwidth, with no elevation pattern or tilt. One efficiency figure per antenna (0.30 for jammers). Validation checks each field's range, not the relations between fields (see the audit in the physics page, A1 to A12).

## Gaps

### G1. "Layering" is not defined

No requirement said what a layer is. Two meanings lead to different problems:

- **Overlap (k-coverage).** At each point of an area of interest, several jammers are effective on each band. This is the backup coverage family of facility location (Hogan and ReVelle 1986).
- **Depth along the approach.** A drone must be under effective jamming for long enough, and far enough out, that its failsafe acts before it reaches the standoff radius. What counts is coverage of the approach routes at a distance of at least speed × time-to-effect.

**Questions.** Q1: overlap, depth, or both? Q2: what time-to-effect should a layer give, and should it come from the drone profile or be set per area of interest?

**Answer (Seb, 5 Dec 2026).**
> Both of these need to be considered during placement. Overlap matters because effective jamming power is somewhat proportional to the number of independent jammers within range of that point. I meant layering as in adding different jammers within the same bands in multiple locations, and the layered (multiplied) effect over the area of interest and depth along the approach.

And under G9:
> the layering I'm meaning is really the summed power of multiple radios of a given frequency band over a given area, so nodes placed in two different places will have an overlapping area, and that area will be subject to twice the jamming power, for example. Therefore I am meaning the layering of jamming signals, rather than raster layers or similar.

**Resolution.** Layering is the linear sum of in-band jamming power from every jammer on a band (EQ-JAM-4), measured over each area of interest (OPT-022) and in depth along the approaches (OPT-023); D23.

- **Physics note:** jammer powers add in linear units. Two equal jammers give twice the power, which is +3 dB of J/S, not double the dB figure; four give +6 dB. So the effect is proportional to the number of equal jammers in linear power, as Seb says, and logarithmic in dB.
- **Still open (O8):** Q2, the source of time-to-effect. Proposed default: from each drone profile (time for the link to drop, plus failsafe timer, plus response), with a per-area override.

### G2. No requirement ties bands to the threat

Nothing stated which bands must be layered over an area of interest, or with what weight. Threats are moving: reports describe FPV control spread across roughly 200 to 1,500 MHz, and one system hopping across six bands.

**Questions.** Q3: required bands per area of interest, or derived from the threat mix? Q4: fixed ranges you supply, or derived from the drone profiles?

**Answer (Seb, 5 Dec 2026).**
> derived from the threat mix. The band should be fixed ranges which are supplied. All of this should be configurable to the user. In terms of weighting, again this should be configurable with some default.

**Resolution.** A band plan of user-supplied fixed ranges with a generic default (THR-020); the bands to deny over each area and their weights come from the threat mix, configurable with a default and a per-area override (THR-021); D29.

### G3. Four fixed slots versus N configurable

**Questions.** Q5: one fixed product or a family of node types, and what slot mix? Q6: which bands per slot type, and switchable during a mission?

**Answer (Seb, 5 Dec 2026).**
> Again, this needs to be configurable. JAM-001 is correct. However, slots need to be configurable. Each slot has different power requirements and RF characteristics, which should also be configurable, and the user should be able to 'design' nodes and save the node designs, but this could also be something which could be run through an optimiser or an RL loop. There could be a set of 'default' nodes or templates for the user to use or edit.

**Resolution.** JAM-001 stands (N configurable), amended so each antenna sits in a slot from a saved slot design. Node and slot designs are designed, saved and reused, with generic templates (JAM-017); each slot has its own RF and power characteristics (JAM-018). Searching over designs by optimisation or RL is recorded as OPT-029 (later); D27.

- **Still open (O9):** can a slot change band during a mission? Proposed default: no, the band is fixed per run.

### G4. Strategy and antenna type are not linked

**Question.** Q7: which strategy goes with which antenna type, and is that hardware or convention?

**Answer (Seb, 5 Dec 2026).**
> I'm not sure, this is what needs researching.

**Research (5 Dec 2026).** The strategy is a property of the signal generator and amplifier; the antenna type sets where the power goes. So the pairing is a convention, and the hard limits are bandwidths:

- **Antenna type** decides spatial coverage. An omni spreads power over 360°, so it gives less radiated power in any one direction than a directional antenna with the same transmitter (a 60° beam concentrates it into about one sixth of the azimuth plane), but needs no bearing.
- **Strategy** decides spectral coverage. Barrage spreads power over a wide band, so less of it falls inside any one victim channel (EQ-JAM-2) and it disturbs everything else in that band; spot concentrates it on the channels a target uses; a follower needs a receiver to find the channel first (JAM-008).
- **Hard limits:** the jamming bandwidth must fit the amplifier's instantaneous bandwidth, and the band must lie inside the antenna's operating range (EQ-JAM-6, EQ-ANT-6). A follower needs a receiver on the node.
- **Convention, used for the generic templates:** omni with barrage or sweep for area defence with no bearing information; directional with spot or barrage toward an expected approach, for range.

**Resolution.** Any strategy is allowed on any antenna type, subject to the bandwidth limits and, for a follower, a receiver (JAM-019). Templates follow the convention above. Commercial multiband systems combine a wideband amplifier, several signal generators and a choice of directional or omni antennas, which fits this model (vendor description, not independent).

### G5. Directional antennas need a pointing rule

**Question.** Q8: fixed bearing or slewed onto detections?

**Answer (Seb, 5 Dec 2026).**
> do not include slewing - stick to a fixed bearing.

**Resolution.** Fixed azimuth and downtilt per directional slot, set by the user or the optimiser (JAM-020, OPT-027); D25. A fixed bearing misses threats from elsewhere, so robust bearings need the scenario ensemble (P5 in the problems page).

### G6. No elevation pattern

A vertical omni has a null straight up, so a drone close to and above a node can fall into a coverage hole where it matters most.

**Question.** Q9: do you have elevation patterns, or may generic ones be used?

**Answer (Seb, 5 Dec 2026).**
> no I do not have elevation patterns, but use generic ones and label them as generic, then make them configurable and let the user save these configs too.

**Resolution.** Generic reference patterns derived from gain and beamwidths (ITU-R F.1336), labelled generic; user patterns saved with the slot design (JAM-022); applied with the elevation angle to each receiver (RF-031, EQ-ANT-3, EQ-ANT-4). Gain and beamwidth must agree (EQ-ANT-1, EQ-ANT-2), so a configured pattern cannot claim gain it cannot have. Reference constants to confirm against the source (Y1).

### G7. Co-site interference between a node's own antennas

**Questions.** Q10: constraint or report only? Q11: isolation per slot pair, or generic?

**Answer (Seb, 5 Dec 2026).**
> yes, co-site interference should constrain placement and configuration in the optimiser, and the user should be alerted whether or not the optimiser is used when placing.
> use a generic isolation figure per slot pair and let it be configured and saved by the user.

**Resolution.** JAM-021 and OPT-028. Under the physics rule, the generic isolation is **derived** from the slots' spacing, arrangement, gains and filter rejection (EQ-COS-1 to EQ-COS-3), not entered as a free number, so a design cannot claim 80 dB of isolation between two antennas 10 cm apart with no filter. The user may enter a measured value per slot pair, which is saved with the node design and labelled measured.

### G8. Power draw depends on strategy, not just output power

**Questions.** Q12: DC power per slot? Q13: worst-case or expected duty cycle for endurance?

**Answer (Seb, 5 Dec 2026).**
> no I don't have it, nor can I estimate it right now, but this should be something that can be calculated. Again, let this be configurable.

**Resolution.** Draw is calculated per slot from its amplifier class, efficiency at the operating frequency, maximum output and idle draw, and the strategy's duty cycle, giving peak and average draw (JAM-018, PWR-001, EQ-PWR-1 to EQ-PWR-4). Efficiency is bounded by the amplifier class. Generic defaults, labelled, until real figures exist.

- **Still open (O10):** Q13. Proposed default: every jammer transmitting for the whole mission (worst case), with the expected duty cycle from the threat timeline as an option (PWR-016).

### G9. The two priorities conflict

**Questions.** Q14: strict priority or weighted trade? Q15: do layers need independent power?

**Answer (Seb, 5 Dec 2026).**
> Yes so this needs to be considered in the optimisation. We can't have every node placed on the same building. It should be a weighted trade. But equally, there's something around not looking for the singular optimal placement of a node, but rather the optimal placement for a given node given it's slotted equipment. [...]

**Resolution.**

- **Weighted trade** between power and layering (OPT-024); D24.
- **Diversity:** a configurable penalty for concentrating nodes on one building or one power source (OPT-025). This is used instead of a hard rule that layers need independent power.
- **Configuration-aware placement:** the optimiser places nodes of given designs, choosing positions, heights, bearings and supplies for each design's slotted equipment (OPT-026).

### G10. Existing power data is weak

**Question.** Q16: what is known about existing power, and from where?

**Answer (Seb, 5 Dec 2026).**
> We can infer based on power lines or what a typical building might have in terms of power, however, this too should be configurable. A user should be able to click on a given building and select whether or not it has power. They should be able to click and drag over an area to select buildings and toggle their power too, as there are often many buildings in a given area.

**Resolution.** Click a building, or drag a box or draw an area, to set or clear power (PWR-013). Power is inferred where not set, shown as inferred, with editable rules (PWR-014). Every source has a capacity, inferred by kind and building type where unknown, labelled (PWR-015).

### G11. Emitting draws attacks

**Question.** Q17: is survivability an objective now?

**Answer (Seb, 5 Dec 2026).**
> node survivability is an objective later.

**Resolution.** D28. OPT-002 keeps detectability in the objective list for later.

### G12. Calibration of the highest-fidelity part

**Question.** Q18: is there measured data to calibrate against?

**Answer (Seb, 5 Dec 2026).**
> I don't have that data, but this too should be configurable by the user, or they should be able to be imported, though I don't know the format of that data.

**Resolution.** Generic published values, labelled, until data exists (M1). Measured RF data and failsafe timings importable (RF-032), in a CSV and GeoJSON point format chosen by ADR.

- **Still open (O11):** the import format. A minimal proposal: one row per sample with position, height, frequency, transmitter id, received power in dBm, and optionally J/S or link state and a timestamp.

### G13. Several placements, not one (raised by Seb, 5 Dec 2026, second round)

> I think there's something around also the optimal placement not being necessarily to find *one* optimal place, rather multiple, up to N (which the user can select).

**What the requirements had.** The Pareto set (OPT-003, OPT-018, VIEW-004) gives several layouts, but they trade objectives against each other rather than offering near-equal alternatives, and their number is not set by the user. SIM-009 re-simulates the best N internally. OPT-007 locks nodes and re-optimises the rest. The PSO returns one best layout.

**Answers (Seb, 5 Dec 2026).**
> I'm using N to mean 'any number of' during our conversations.

> For what makes the layouts different - the node configuration and where it's located, and the resulting power draw and coverage over a certain band.

> The optimiser should exist as a decision-assistive tool.

**Resolution.**
- The optimiser is a decision aid (OPT-030, D30).
- It returns a user-set number of alternative layouts, ranked, each distinct in node design or location, power draw, or per-band coverage, with its gap to the best (OPT-033, D31).
- Per-node alternative sites and a per-design gain map are a Should (OPT-034).

**Still open (O12):** default thresholds. Proposed: 100 m, 10 % of draw, 5 % of points on any band, at most 10 % below the best score, 5 alternatives.

### G14. Different designs have different best places

> And again, this becomes multifaceted because the optimal placement for one node with a certain configuration within it's slots, will be different to another node, with different slots.

**What the requirements had.** OPT-026 placed nodes of given designs, but nothing said designs are assigned to sites jointly, and the PSO encoding had no design per node.

**Resolution.** Designs are assigned to sites jointly, accounting for what the other nodes already provide on each band (OPT-035); the PSO carries a design per node (OPT-014 amended); reports show each node's design and per-band contribution (OPT-021 amended).

- **Maths note:** with the layering credit linear in power and capped at the requirement, the objective is submodular, so greedy (site, design) placement has a known quality bound. A hard pass/fail threshold is not submodular, because two weak jammers can cross it together. See the problems page, 6a.2.

### G15. Which designs, how many, within what budget

**Answer (Seb, 5 Dec 2026).**
> user should be able to give maximum per-design counts as well as specifics. Yes, the optimiser should be able to choose a mix from the saved designs within a budget, but the user should also be able to select which designs should be considered through a tickbox. The budget type should also be able to be selected by the user.

**Resolution.**
- **Design inventory per run:** a tickbox per saved design, and an exact or maximum count per design (OPT-031).
- **Budget:** the type is chosen by the planner: total node count, total cost (design cost plus supply cost; designs gain a cost, JAM-017) or total peak draw. Every layout reports its use of all three (OPT-032); D32.

### G16. Node design inside the optimisation

> And, then there's a question of the 'design of nodes'.

**What the requirements had.** JAM-011 (S, P3) made antenna count, function and role optimiser variables; OPT-029 (F, later) searched over designs; JAM-017 covered design by hand.

**Answer (Seb, 5 Dec 2026).**
> Jam 11 should not be retired, but it should reference section 14b like opt-29.

**Resolution.**
- JAM-011 is kept and bounded by section 14b (D33).
- Three levels are stated in the problems page, 6a.4:
  1. Fixed designs and counts.
  2. Selection from the inventory within a budget. Levels 1 and 2 are in scope now.
  3. Design synthesis: a bilevel search, with RL as the outer search (JAM-011, OPT-029, later).

**Note:** JAM-011 is S at P3, while OPT-029 is F (later). They cover overlapping ground, since both search over design variables. If both should land together, one of the two tiers needs to change.

## Still open

| Item | Question | Proposed default |
| --- | --- | --- |
| O8 | Source of time-to-effect (Q2) | from each drone profile, with a per-area override |
| O9 | Band switching during a mission (Q6) | no: band fixed per run |
| O10 | Duty-cycle assumption for endurance (Q13) | every jammer transmitting for the whole mission |
| O11 | Format of measured data (Q18) | CSV and GeoJSON points; decide by ADR |
| O6 (rest) | Default weights between layering, depth, power and diversity; required J/S margin per band | proposals in the Optimisation problems page |
| Y1 | Reference pattern and isolation constants to confirm against ITU-R F.1336-5 and M.2244 | as in the physics page, labelled generic |
| O12 | Thresholds for distinct alternatives, and how many | 100 m or different design; 10 % of draw; 5 % of points on a band; gap 10 %; 5 alternatives |
| JAM-011 tier | S at P3 against OPT-029 at F (later) | keep as is until design synthesis is scheduled |

## Sources

- Hogan and ReVelle, [Concepts and Applications of Backup Coverage](https://pubsonline.informs.org/doi/fpi/10.1287/mnsc.32.11.1434), Management Science 32(11), 1986. Fadda, Ljubić and Manerba, [A tailored branch-and-Benders-cut approach for backup covering problems](https://iris.polito.it/retrieve/15c719be-8682-499f-a134-b331524b5739/2026_A-tailored-branch-and-benders-cut-approach-for-backup-covering-problems%20-%20Fadda%20et%20al_JoC.pdf), INFORMS J. Computing, 2026.
- Band shifts: [IEEE Spectrum, How Ukraine's killer drones are beating Russian jamming](https://spectrum.ieee.org/ukraine-killer-drones); [Ukrainska Pravda, A shield against FPV drones (Aug 2025)](https://www.pravda.com.ua/eng/articles/2025/08/08/7525279/); [ESD, Beyond the drone line (Jun 2025)](https://euro-sd.com/2025/06/articles/44741/beyond-the-drone-line-lessons-from-the-drone-war-in-ukraine).
- Strategy and antenna type: [RF Essentials, omnidirectional RF jamming in counter-drone systems](https://rfessentials.com/industry-news/radar-defense/omnidirectional-rf-jamming-counter-drone-systems/); [Rohde & Schwarz counter-UAS use case](https://www.rohde-schwarz.com/ua/_258404.html) (vendor claims, not independent).
- Co-site interference: [ITU-R M.2244 (2011)](https://www.itu.int/dms_pub/itu-r/opb/rep/R-REP-M.2244-2011-PDF-E.pdf); [L-com, preventing self-jamming in drone payloads](https://www.l-com.com/resources/blog/military-drone/preventing-self-jamming-drone-payloads); [L-com, filtering co-site interference](https://www.l-com.com/resources/blog/military-drone/filtering-co-site-interference-multi-role-drones); [US patent 8737909, digital co-site mitigation](https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/8737909).
- Elevation patterns: [ITU-R F.1336-5 (2019)](https://www.itu.int/dms_pubrec/itu-r/rec/f/R-REC-F.1336-5-201901-I!!PDF-E.pdf); [IEEE Spectrum, donut pattern null at zenith](https://spectrum.ieee.org/new-antenna-will-boost-uav-communication-with-satellites); [Badi et al., drone body effect on antenna patterns, IEEE TVT 2020](https://s2.smu.edu/~camp/pubs/badi_tvt2020.pdf).
- Power amplifiers: [everything RF, RF power amplifiers in counter-UAS](https://www.everythingrf.com/community/rf-power-amplifiers-in-counter-uas-systems-requirements-selection-and-applications); [Empower RF model 1211](https://incompliancemag.com/empower-rf-systems-c-uas-rf-amplifier-module-model-1211/).
