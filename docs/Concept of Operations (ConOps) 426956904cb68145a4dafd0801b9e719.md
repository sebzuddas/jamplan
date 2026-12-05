# Concept of Operations (ConOps)

**Version 2.5, 5 Dec 2026.** v2.5 (Seb): nodes are built from saved node and slot designs, each slot with its own RF and power characteristics; layering is the summed jamming power of several jammers on a band over an area and along the approaches; power and layering are traded, and nodes are spread across buildings and supplies; directional antennas hold a fixed bearing; everything configurable is bounded by the physics (a value that contradicts its governing equation is refused). v2.4 (Seb): runs are simulated headless, stored, then visualised; many runs execute in parallel and each is scored; the placement of RF equipment exports as GeoJSON for other software, with run and autonomy-log exports later; vehicles are multirotors and fixed-wing first, with transceivers whose analog or digital links degrade differently; power can come from existing infrastructure, with generators and batteries as costlier fallbacks; the tool installs on Windows laptops with no Docker. What Bullet Proof does and how it is used, never how it is built. Architecture is on the Logical decomposition page; requirements trace to the thread labels below (DRM-xxxx). Supersedes v1.0 (28 Nov 2026). v2.0 makes RF nodes dual-role (blue comms and red-link jamming), adds blue autonomous systems, weather and damage, scenario comparison and fidelity modes, and replaces the hackathon framing with product phases. Source: Seb's decisions of 30 Nov 2026 and the research chat of the same day.

## 1.0 Introduction

**1.1 Purpose.** Let a planner design an RF layout on real terrain that keeps blue autonomous systems, teams and command posts connected and, where needed, denies the links that adversary drones depend on. The planner powers the layout, tests it against blue missions, red threats, weather, damage and asset failure, optimises it under constraints, and compares scenarios reproducibly. The same core serves disaster-relief communications planning, EW defence, and missions that need both. **Where the value is (Seb, 1 Dec 2026):** pairing the geospatial picture with a realistic RF model, jamming dynamics and behaviours that users can parameterise, and the optimisation component. **Boundaries.** Simulation only: no transmission, no connection to real emitters. Deception and spoofing (DRFM, range and velocity gate pull-off, protocol and GNSS spoofing) are out of scope by Seb's instruction. No cloud: everything runs on one machine in the field.

**1.2 Terms.**

- **Area of Interest** (AoI): a point or area to defend or to cover with priority. A power station can be one. Each AoI can carry a priority weight for the optimiser (v2.4).
- **Defensible Assets**: assets that move across an AoI which need to be preserved. 
- **Threat profile** (the bullet): an adversary (red) autonomous or remotely piloted aerial system (a drone). Threats are parameterised, or arranged as waves in levels of rising difficulty. Jamming never touches the airframe, only the RF links the drone depends on (command, video, navigation, mesh), so the drone's autonomy level is the main difficulty lever.
- **Blue vehicle:** an own autonomous system (UAV or UGV) with a mission, which depends on links provided by the layout.
- **Red vehicle:** an adversarial autonomous system (UAV or UGV) with a mission, which depends on adversarial links which are not components of the layout.
- **Command post:** a blue site that terminates blue links (ground station, coordination centre).
- **Node:** one RF site carrying N antennas (typically four, set per node) on a platform with a maximum mast height (fixed mast, vehicle, or airborne relay). Each antenna has its own function (comms or jam), type, power range, waveform, gain, strategy if jamming, and role. **v2.5:** each antenna sits in a slot whose RF and power characteristics come from a slot design; a node design holds the slots and their arrangement on the mast. Planners design, save and reuse node designs, starting from generic templates. Directional antennas point at a fixed bearing.
- **Layering (v2.5):** several jammers on the same band reaching the same place. Their powers add: two equal jammers give twice the jamming power (+3 dB). A planner wants enough layering over each area of interest on the bands the threats use, and early enough along each approach for a drone's failsafe to act before it arrives.
- **Role:** the link class an antenna is assigned to provide (command and control, data or video, relay or backhaul) or deny (command, video, navigation, mesh), or unassigned. A planning label; the physics depend on band, waveform, strategy, power and gain.
- **Fratricide:** blue jamming that degrades a blue link. The tool always reports it.
- **Power source:** existing infrastructure in the map (power station, building with mains, transformer, power line reached through a substation or transformer), a generator the player places, or a battery. Generators and batteries are always available but cost more (v2.4).
- **Transceiver:** a radio on a vehicle or node (command, telemetry, video, mesh, GNSS). Its link is analog (degrades gradually) or digital (holds, then fails sharply) (v2.4).
- **Run:** one headless simulation of one scenario with one seed. Every run is stored and scored, and the app replays it from the stored data (v2.4).
- **Fidelity mode:** Planning (fast, coarse), Operational (full scenario), Engineering (highest-fidelity engines where installed) or Batch (headless, many runs).
- **J/S:** jammer-to-signal power ratio at the victim receiver, in dB. **Burn-through:** the link survives because the wanted signal at the receiver exceeds the jamming ([Adamy, JED](https://www.thefreelibrary.com/Jamming+technique+-+burn-through.-a018583640)).

## 2.0 Documents

Binding: Wireless Telegraphy Act 2006 section 68. Reference: Adamy, JED 1996; Warrington, JED 2022 ([JED](https://www.jedonline.com/2022/08/17/jamming-efficacy-of-communications-links/)); MORA v2.5; ITU-R P.1812, P.676, P.838, P.530 (chat, not re-checked). Licence review is deferred at Seb's instruction.

## 3.0 The envisioned system

**3.1 Needs and objectives.** See the assessment, section 3.

**3.2 Actors.**

| Actor | Role | Responsible for |
| --- | --- | --- |
| Planner (EW or disaster relief) | designs layouts, sets constraints, runs sims, compares scenarios, reads tradeoffs | choosing a layout; accepting model limits |
| Comms deployment team | finds fast relay placements under power, height and access limits, then trials them across many scenarios | the deployable plan and its deployment time |
| Autonomy team | connects its own vehicle models or autonomy stack and tests it under comms degradation, weather and failures | its system's behaviour; calibration of its models |
| Operator (autonomy demo) | confirms or edits an engagement proposal | the go decision; always human |
| Scenario author | defines drone profiles, levels, blue missions, weather timelines, damage events | realism of the scenario set |
| Reviewer (EW, RF and drone expert) | checks models, parameters and calibration | signing off assumptions |
| System | simulates, optimises, reports | correctness of the maths; reproducibility |

**3.3 Interfaces.**

| Interface | What crosses | Direction | Notes |
| --- | --- | --- | --- |
| Terrain source | elevation grid for the extent | in | Copernicus GLO-30 by default, cached offline |
| Imported datasets | GeoTIFF, GeoJSON, GeoPackage layers, roads, buildings, flood extents | in | packaged into a local project before going to the field |
| Scenario document | nodes, antennas, power sources, blue vehicles, command posts, missions, drones, levels, weather timeline, damage events, constraints, objectives, seeds | in and out | one GeoJSON-based schema for config, plan and output, so any export loads as a config; versioned, with a published JSON Schema |
| Experiment designs | base config, parameters to vary, ranges, sampling method (Latin hypercube by default) | in | the system writes one config per sample plus a manifest, and runs them in batch |
| Platform registry | vehicle models per physics backend and their links | in | lets other vehicle types be added later |
| External autonomy stacks | observations, commands, link conditions | both | ROS 2 bridge, MAVLink (PX4 SITL) or local API; from Phase 4 |
| External engines | world state in; propagation, network or physics results out | both | JSBSim, ns-3, Gazebo, and Sionna RT as a future reference, behind adapters; optional, deferred, local processes, never containers |
| Plan export | the layout as GeoJSON in WGS84: nodes with antennas, connections, routes, areas, optional coverage and J/S contours | out and in | opens in QGIS or any GIS; reloads into Bullet Proof |
| Placement export (v2.4) | the placement of RF equipment alone as GeoJSON in WGS84: Z as ellipsoidal height, heights above ground and sea level (EGM2008) as properties, RF values in RF-planning units | out | for other RF planning software; the guaranteed short-term output |
| Run and autonomy-log export (v2.4, future) | recorded trajectories, link samples, events; vehicle commands, link events and behaviour decisions | out | format chosen later |
| Local store (v2.4) | runs, traces, scores, job queue | inside the machine | bundled with the app, empty at install, never leaves the machine except in an exported project bundle |
| Experiment records and reports | layout, assumptions, versions, seeds, metrics, comparisons | out | text and tables; rerunnable |
| Simulated vendor systems | native configs and status | both | two fictional vendors |

**3.4 Modes.** The view (2D map or 3D) and the fidelity mode are independent of the mode. Both views are drawn by the Tauri desktop app. **v2.4:** in Plan mode coverage and J/S update live as nodes move; every simulation (Simulate, Campaign, Optimise, Compare) runs headless in background workers and writes its data to the local store, and the app then plays back that stored data, so viewing never slows the simulation.

| Mode | Entry | What runs | Exit |
| --- | --- | --- | --- |
| Plan | start, or after Analyse | placement, parameters, power, live J/S and comms coverage maps | run, optimise |
| Simulate (Sandbox) | run pressed | blue and red vehicle motion, weather, link quality, outcomes, every knob editable | run ends |
| Campaign | menu | levels in order, scoring, next level | pass or fail, back to Plan |
| Optimise | optimise pressed | headless evaluations across a scenario ensemble, Pareto set grows | stop or budget reached | -> optimise needs to be a function within 'plan'. 
| Compare | variants selected | baseline and variants side by side, Monte Carlo per variant | back to Plan |
| Analyse | after a run | metrics, replay, tradeoffs, breaking level, failure events | back to Plan |
| Autonomy demo | enabled | detection, proposal across vendors, confirm | operator decision |

**Fidelity modes** (chosen per run, recorded in every result): Planning for fast placement and coverage estimates; Operational for full scenarios with vehicles, weather and link quality; Engineering for the highest-fidelity engines installed (ray tracing, packet-level network, detailed physics); Batch for thousands of headless runs and RL. A typical flow screens hundreds of candidate layouts in Planning and re-runs the best ten in Operational or Engineering. Cheap models drive the particle swarm search; the strong candidates it finds are then simulated in full and their traces kept (v2.4).

**3.5 Capabilities.**

| Capability | Actor | Supporting activity |
| --- | --- | --- |
| Load a site from lat/long | Planner | terrain fetch or cache, resampling |
| Switch 2D map and 3D | Planner | same scene, two views |
| Place and configure nodes with N antennas, comms or jam | Planner | asset library; per-antenna panel with validation |
| Power the layout | Planner | map power stations, generators, batteries, unmet draw shown |
| Define drones and levels | Scenario author | profile and level editor (levels are data files) |
| Define blue missions, weather and damage | Scenario author | task editor, weather timeline, scheduled events |
| See the effect | Planner | J/S heatmaps, comms coverage and SINR maps, connectivity graph, link states, line of sight |
| Run Monte Carlo and find the breaking level | Planner | headless trials, campaign sweep |
| Optimise under constraints | Planner, comms team | exact coverage seed, NSGA and particle swarm (both Rust), search over a scenario ensemble, Pareto view, plan export |
| Compare scenarios reproducibly | Planner, comms team | baseline and variants, experiment records, reports |
| Explore a design space | Planner, comms team, autonomy team | generate hundreds of configs by Latin hypercube or similar sampling from one base config, run them headless, read the summary table and sensitivities |
| Test an autonomy stack | Autonomy team | integration level 1, 2 or 3; identical conditions for A/B runs |
| Defend a convoy | Planner | route, exposure windows |
| Press go across vendors | Operator | allocation per antenna across simulated vendors |

**3.6 Jamming model.** Each antenna runs exactly one strategy. MVP: spot, barrage, sweep. Stretch: follower (listens, detects the channel in real time and fires a spot jammer there; the primary counter to fast frequency hopping), pulse or gated noise, comb (evenly spaced tones against multi-carrier signals). Descriptions are from Seb's brief. Example node (generic, illustrative): omni spot on the command band; directional sweep on the video band; sector barrage on the navigation band; and a follower aimed at hoppers. **v2.5:** any strategy can run on any antenna type; what limits a slot is its amplifier's instantaneous bandwidth and its antenna's operating band. Omni antennas with barrage or sweep suit area defence with no bearing information; directional antennas concentrate power toward an expected approach. The antennas on one node can interfere with each other (co-site interference); the tool warns when they do and the optimiser avoids it.

**3.7 Drone model.** Autonomy ladder (my design, generic, for review by a drone practitioner, open item T10):

| Level | Description | What jamming can do |
| --- | --- | --- |
| A0 | remotely piloted, analog video, fixed channel | cut command and video |
| A1 | remotely piloted, digital link, spreading or hopping | needs more J/S, wider or follower coverage |
| A2 | GNSS waypoint flight, link for supervision | deny navigation and link |
| A3 | inertial or visual navigation, continues after link loss | stops the link, not the mission |
| A4 | autonomous terminal homing after link loss | must act early |
| A5 | fibre-optic tether, no RF link | unaffected; reported as residual |
| A6 | coordinated swarm, mesh plus A2 to A4 members | attack the mesh and members |
| A5 is real: fibre-optic FPVs have no radio link to jam ([Atlantic Council](https://www.atlanticcouncil.org/blogs/ukrainealert/fiber-optics-drones-have-emerged-as-critical-kit-for-both-russia-and-ukraine/)). The other rungs are a modelling ladder, not a catalogue. |  |  |

**Campaign levels (draft).** Each level is a data file of waves.

| Level | Name | Mix | Tests |
| --- | --- | --- | --- |
| L1 | Scouts | 1 to 2 A0, one bearing | basic coverage, burn-through |
| L2 | Pair | about 4 A0 and A1, two bearings | required J/S, bandwidth |
| L3 | Hoppers | A1 with hopping | strategy choice |
| L4 | Navigators | A2 GNSS drones | navigation-band denial |
| L5 | Low flyers | A0 to A2 using terrain masking | line of sight, node siting |
| L6 | Self-reliant | A3 and A4 | the honest limit of jamming |
| L7 | Fibre-optic | A5 mixed in | residual RF cannot address |
| L8 | Swarm | A6, several bearings, adaptive channels | capacity, multi-vendor, press go |
| Difficulty knobs: count, simultaneity, spacing, autonomy mix, number of bearings, altitude and terrain masking, link types, speed, adaptiveness. From L6 up, jamming alone cannot protect the asset; the tool reports that leakage separately and says another layer is needed. |  |  |  |

**3.7b Comms model (new in v2.0).** Comms antennas provide links to blue receivers: vehicles, team radios and command posts. Each blue link has a modulation class, data rate and required SINR. Interference at a blue receiver includes every other emitter, blue jammers among them, so a layout that jams red links in a band blue also uses shows the cost as fratricide. Link quality flows in one direction through separate models: propagation (path loss, terrain, buildings, weather) gives received power and SINR; the link model turns SINR into packet error, throughput and latency; an optional network model (ns-3) adds routing and congestion; the vehicle's autonomy then receives delayed or lost messages and reacts. **Analog and digital links (v2.4).** Every vehicle carries transceivers. An analog link (for example FM video) degrades gradually: the picture worsens but the pilot can often still fly, and a jammer takes over only once it is stronger than the wanted signal by the capture ratio. A digital link stays near-perfect until it reaches its threshold, may step down its data rate, then fails sharply; spreading or hopping makes it harder to jam. When a link is lost for longer than the vehicle's failsafe timer, the vehicle applies its comms-loss behaviour. Antennas are fixed to the airframe, so a banking aircraft can lose a link while still in line of sight. Users can set every curve and timer. Relays form a connectivity graph; the planner sees hop count and the number of independent paths (k) to each critical location, because a layout with less coverage but two independent paths can be worth more than one with more coverage and a single point of failure.

**3.7c Environment, weather and damage (new in v2.0).** Weather is a timeline: rain, wind, temperature, humidity, visibility. Rain and gas attenuation depend on frequency (ITU-R P.838, P.676); no flat penalty. Wind changes aerial vehicle motion and energy use. Flood extents remove road access and ground sites. Damage events alter buildings, cut power sources or disable nodes at scheduled times. Detailed flood or weather models are optional adapters, not the default.

**3.8 Power model.** Each node draws power set by its antennas' radiated power, a configurable efficiency and overhead, and is bounded by a per-node power budget (parameterised). Supply comes from a power station in the map (reached by a cable run up to a configurable length, with a cost per length), from a generator the player places (capacity, endurance, cost), or from a battery. The planner sees unmet draw and endurance against the mission duration. **v2.4:** existing infrastructure also includes buildings with mains, transformers and power lines (a transmission line only through a substation or transformer), imported from open map data where available and editable by hand. Generators and batteries are always available as fallbacks at a higher cost, so the optimiser prefers existing supply where it can. **v2.5:** a node's draw depends on its amplifiers' efficiency, their idle draw and how often each jammer transmits (a barrage jammer transmits all the time; a follower only when a threat is present): supplies are sized for the peak, endurance uses the average. Whether a building has power is inferred from nearby lines and the building type, and the planner can set it by clicking a building or selecting an area of buildings at once. Power is a trade against layering, not an absolute rule, and the optimiser avoids putting every node on one building or one supply.

**3.9 Extensibility.** Drones, blue vehicles, convoy vehicles and airborne relays are platform-registry entries, so ground, fixed-wing or surface vehicles can be added later without changing the core. **v2.4:** multirotors and fixed-wing aircraft come first, ground vehicles later. Native flight models are the default; JSBSim (fixed-wing) and MuJoCo (ground) are later, optional backends. Autonomy teams integrate at one of three levels: (1) native vehicle models for lightweight planning; (2) a physics backend (JSBSim, then MuJoCo, Gazebo Harmonic, PX4 SITL) for detailed simulation; (3) their own autonomy stack over ROS 2, MAVLink or a local API. Backends do not give identical results, so each registry entry states its calibration per backend.

**3.10 Two-team play and learning.** Two teams can play the same scenario: blue (defence) controls layout and antenna behaviour, red (attack) controls the waves, within budgets that make each drone autonomy level cost something. Either team can be a human, a scripted agent, the optimiser, or a trained RL policy. The environment is built to be compatible with PufferLib ([puffer.ai](http://puffer.ai)) so policies can be trained on top. The campaign levels are the training curriculum. Trained policies are scored by breaking level and P(protect) on held-out seeds and levels.

## 4.0 Environment

Terrain, vegetation and buildings (from the surface model, and as 3D footprints where available), roads, weather timelines, flood extents and damage, power stations in the map and player-placed generators, the locations to protect and the operating areas to serve. Venue: field laptops with limited resources and no reliable connectivity, so everything runs offline from a packaged local project. **v2.4:** most users run Windows, some Linux, on performant business laptops with a CPU and integrated graphics only (no NVIDIA GPU). Every mode runs on the CPU; integrated graphics may speed some calculations. Development and CI use a Docker image; the field build is a native install that needs no Docker, administrator rights, network, account or cloud service, and brings its own local database, empty at first.

## 5.0 Support environment

Single-user local tool, like a strategy game you download rather than a multiplayer service. Automated: tests that check the maths on every build. Human: all model and parameter judgement, calibration against measured data, and every autonomy go decision. No outward actions.

## 6.0 Operational scenarios

**6.1 Nominal.**

- **[DRM-0100] Site defence.** Planner enters a coordinate, terrain loads, a protected asset is marked with a standoff radius. Planner places nodes, configures each antenna, powers them, picks a level, runs 200 trials. Result: P(protect) with interval, J/S maps, the residual from drones jamming cannot stop.
- **[DRM-0150] Campaign.** Planner starts at L1 with a node budget, plays levels, passes or adjusts. A pass needs P(protect) at or above a per-level threshold (default proposal 0.9). A saved layout can be swept across all levels to find its breaking level, the first level it fails.
- **[DRM-0200] Convoy.** Planner draws a route along a road, sets speed and vehicles, adds nodes along the road or escort nodes. Result: exposure windows below the planner's threshold.
- **[DRM-0250] Power planning.** Planner sees map power stations, places generators, connects nodes, and reads unmet draw and endurance. A node without enough supply is flagged and cannot be run. (v2.5) The planner marks which buildings have power, one by one or by selecting an area, and sees peak and average draw per node.
- **[DRM-0300] Generative layout.** Planner draws allowed regions and exclusion zones, sets max nodes, chooses the node designs to place and the power sources, picks objectives (v2.5: layering over each area of interest and along the approaches on the bands the threat mix uses, power cost, and spread across buildings and supplies). v2.5: the planner ticks which saved node designs may be used, sets exact or maximum counts for any of them, and picks a budget (number of nodes, cost or peak power) within which the optimiser chooses the mix. The optimiser assists; it does not decide: it returns as many distinct alternative layouts as the planner asks for, each explained (designs and sites, power draw, coverage on each band, what it gives up), and the planner edits, rescores and chooses. The optimiser returns a Pareto set. Planner picks a point; the layout appears with a plain statement of what is given up against the baseline.
- **[DRM-0400] Press go.** A drone wave is detected. The system proposes an allocation of antennas across two simulated vendors with different native formats. Operator confirms or edits; the rationale is logged.
- **[DRM-0500] Demo script (three minutes).** Load site, show map power stations, place a node with four antennas of different roles, show J/S in 2D then 3D, run L1 to L3, show burn-through and the A5 residual, run the optimiser, pick a Pareto point, run the convoy, press go. Kept as the EW demo; phase acceptance scenarios are in the architecture page, section 10.
- **[DRM-0900] Reference scenario (new).** One real urban area, two blue UAVs, one blue UGV, two comms relays, one jamming node and a command post. Introduce a building obstruction, a rain front and the failure of one relay; a red wave arrives mid-mission. Chain: place assets, compute coverage, optimise placement, simulate blue tasks and the red wave, degrade comms, observe the vehicles' responses, compare variants. This is the end-to-end proof of the architecture.
- **[DRM-0910] Comms coverage planning.** A comms team draws the operating area and command post, lists candidate sites with mast height and power limits, and asks for placements that cover the area with at least two independent paths to critical locations. Result: a Pareto set over coverage, redundancy, power and deployment time.
- **[DRM-0920] Autonomy team evaluation.** An autonomy team connects its UAV stack (PX4 SITL or ROS 2) and runs it against a set of repeatable scenarios with intermittent comms, a lost command post and weather changes. Result: task success and behaviour under link loss, compared with another stack under identical conditions.
- **[DRM-0930] Robust layout.** The planner evaluates a layout across an ensemble: normal weather, heavy rain, flooded streets, damaged buildings, one relay lost, more interference. Result: mean and worst case per metric, not one idealised answer.
- **[DRM-0940] Scenario comparison.** The planner duplicates a baseline, changes the deployment (two fixed relays versus fixed plus mobile relays), runs Monte Carlo on both and compares them side by side; the experiment records let anyone rerun them and see why the results differ.
- **[DRM-0960] Design of experiments.** A comms team takes its baseline config, declares which parameters vary (relay mast heights 5 to 15 m, transmit power 5 to 50 W, rain rate 0 to 50 mm/h, one relay position anywhere inside a polygon) and asks for 200 Latin hypercube samples. The tool writes 200 configs and a manifest, runs them headless, and returns one output per config in the same format plus a summary table, showing which parameters drive comms availability. Any single sample can be opened in the app, because outputs and configs are the same document.
- **[DRM-0970] Placement hand-off (v2.4).** A comms team draws its areas of interest, marks available power (buildings, transformers, lines) and runs the particle swarm optimiser. The strongest candidate layouts are simulated in full in the background and scored; the team replays the best, picks one and exports the placement of RF equipment as GeoJSON for its RF planning software.
- **[DRM-0980] Batch on a laptop (v2.4).** A planner queues 500 runs. The app spreads them over background workers, keeps the laptop responsive, and shows progress; if one run crashes, the batch continues and reports it. Rerunning with a different number of workers gives the same results.
- **[DRM-0950] Field use.** Before deployment, the team packages terrain, maps and libraries for the region into a project; in the field the laptop runs everything offline and drops to Planning fidelity when resources are short.

**6.2 Off-nominal.**

- **[DRM-0600] Node or power lost.** Dependent nodes go dark; coverage and P(protect) re-evaluate.
- **[DRM-0610] Drone adapts.** A hopper changes channel after being jammed; follower or sweep wins or loses.
- **[DRM-0620] Unjammable drone.** Reported as unaffected by RF means; no protection is claimed.
- **[DRM-0630] Fratricide.** A jammer footprint overlaps blue links (convoy radios, blue vehicle command links, relays, GNSS); the blue cost is flagged and counted in the metrics.
- **[DRM-0640] Out-of-model input.** A band, power or bandwidth outside the supported range is rejected with a message, not clamped.
- **[DRM-0650] Burn-through.** A drone flies toward its operator or the asset and the link recovers; the recovery point is shown.
- **[DRM-0660] Blue link loss.** A blue vehicle loses its command link behind a building or in rain; it applies its comms-loss behaviour (hold, return, move to regain link) and the event log shows the cause chain from weather or geometry to link to behaviour.
- **[DRM-0670] Relay failure.** A relay or its power source fails; blue traffic reroutes where a second path exists, and coverage, k and mission completion re-evaluate.
- **[DRM-0680] Engine unavailable.** An optional engine (Sionna RT, ns-3, Gazebo) is missing or crashes; the run reports it and continues at a lower fidelity only if the user allows it, and the result is labelled.
- **[DRM-0690] Weather outside model validity.** A link's frequency or path is outside a weather model's range; the link is flagged on the model card.

**6.3 Critical events.** End of each product phase, judged by its acceptance scenario (architecture section 10).

**6.4 End state.** Saved scenario, layout, seeds, experiment record and report that reproduce the same result.

**6.5 Stretch scenarios.**

- **[DRM-0700] Player campaign.** A player picks a real-world location, builds and powers a layout, plays levels. If opted in, the result record uploads with the location coarsened.
- **[DRM-0710] Data control.** The player sees what would be uploaded, turns upload off, and deletes everything uploaded.
- **[DRM-0800] Red against blue (stretch).** Two policies play the same level: a blue policy controlling antennas and allocation, and a red policy choosing waves within its budget. Results are scored; an opponent pool of earlier policies and scripted baselines keeps training honest. Run on the fast fidelity tier, validated on the full tier.

## 7.0 Impact

Seb's unpaid time; reputation (a model that overclaims harms credibility more than a narrow honest one; fidelity is not visual realism); legality (never connect to a transmitter); relief teams may act on a plan, so every result carries its fidelity mode and model limits. Stretch only: players may choose sensitive real sites; player location can reveal a home; the retail layer is months of work with no demonstrated revenue.

## 8.0 Risks

See assessment section 7.

## Appendix: acronyms

EW electronic warfare; DEM digital elevation model; J/S jam-to-signal ratio; SINR signal to interference plus noise ratio; MORA modular open RF architecture; RL reinforcement learning; SITL software in the loop; HITL hardware in the loop; UGV uncrewed ground vehicle; UxV uncrewed vehicle of any kind; AGL above ground level; AMSL above mean sea level; EGM2008 Earth Gravitational Model 2008 (geoid). Status: v2.4, 1 Dec 2026.