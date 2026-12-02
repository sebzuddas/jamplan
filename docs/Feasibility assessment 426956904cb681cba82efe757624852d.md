# Feasibility assessment

**Version 2.4, 1 Dec 2026** (v2.0 text follows, 30 Nov 2026). Depth: rough order of magnitude. Decision maker: Seb. Verdict Go was his call before this assessment; this page records why it holds and what would stop it. Supersedes v1.0 (28 Nov 2026). Companion pages: ConOps, System requirements, Logical decomposition and architecture.

**What changed in v2.4 (1 Dec 2026, Seb).** Version aligned with the requirements and architecture. Technical direction tightened, verdict unchanged and not re-scored: native Rust propagation replaces Sionna RT as the baseline; no container runtime in any delivered path; Windows laptops with CPU and integrated GPU only; a bundled PostgreSQL, PostGIS and TimescaleDB store, shipped empty; headless runs in a worker pool, stored then visualised; multirotor and fixed-wing first with native flight models; JSBSim and Sionna RT kept in the requirements but deferred. New risks R24 to R31 and a kill criterion for the store bundle follow from these choices.

**What changed in v2.0.** Scope widens from a one-day EW hackathon tool to a product: an offline RF and autonomy planner whose nodes both provide blue communications and jam red links (Seb, 30 Nov 2026). Disaster-relief communications planning joins EW defence as a mission family; every EW component is kept. The schedule moves from cut lines to five product phases. New technical content comes from a research chat of 30 Nov 2026; claims from it that were not re-checked are marked "chat, not re-checked". Sections 4 (options) and 9 (verdict) were not re-scored for the wider scope; see section 4.

## 0. Identification

| Field | Value |
| --- | --- |
| Idea | Bullet Proof |
| Assessor | Hermes (with Seb) |
| Programme | Standalone |
| Origin | hackathon of 28 Nov 2026 (v1.0); continued as a product from 30 Nov 2026, planned by phases P1 to P5 (section 5.4) |
| Stack | (v2.4) Tauri desktop app over a Rust core and orchestrator; native Rust propagation (P.1812 or ITM), link model and multirotor and fixed-wing models; bundled PostgreSQL with PostGIS and TimescaleDB as the local store; worker-process pool for runs; CPU first with optional `wgpu` on integrated GPUs; JSBSim, MuJoCo, Gazebo, PX4 SITL, ns-3 and Sionna RT as deferred optional backends; Docker for development and CI only; native offline install, Windows first. (v2.0: MuJoCo as default backend and 3D view; external engines from P4.) |

## 1. Problem and opportunity

EW planners place jamming and EW equipment on digital maps, weighing terrain, weather, power sources and the locations to protect, but cannot test the plan against threats or missions. Three gaps: layout under many constraints, simulation against different threat profiles, and mission defence such as a convoy on a road. A structural fourth: jamming systems from different vendors run different software and operators specialise in one, so there is no integrated picture.

The threat is a set of autonomous or remotely piloted aerial systems (drones), parameterised or played as waves in levels of rising difficulty. Jamming only reaches the links a drone depends on, so the autonomy level of the drone is the main difficulty lever, and some drones (fibre-optic, autonomous terminal homing) cannot be stopped by RF means at all.

**The same problem in disaster relief (v2.0).** Teams that deploy temporary communications after a disaster, and teams that build autonomous systems for relief, face the same physics: relays with limited power and mast height on damaged terrain, weather that changes both links and vehicle behaviour, and vehicles that must keep working when links drop. They have no tool that couples geography, RF and autonomy and lets them compare deployments across many scenarios offline. The only difference from EW defence is that some antennas jam the signals adversary autonomous vehicles depend on; Bullet Proof keeps both on one core, which also exposes fratricide (blue jamming that hurts blue links).

**Prior art, wider scope (chat, not re-checked).** The landscape is fragmented. GIS platforms (QGIS, GDAL, CesiumJS) handle geography. RF planning tools handle propagation and coverage; ATDI HTZ Communications offers terrain and building databases, many propagation models, automatic site selection, frequency assignment, interference analysis and UAV links, which shows how much of static RF planning is solved commercially. Ray-tracing (NVIDIA Sionna RT, Wireless InSite) and network simulators (ns-3) model channels and packets. Robotics simulators (MuJoCo, Gazebo, PX4 SITL) handle vehicles. RL platforms (PufferLib) train policies. Defence simulation, digital twin and emergency-management platforms overlap with parts of this. The unclaimed part is one offline application in which geography, RF and autonomy influence each other in a closed loop, with repeatable scenario comparison and constrained, robust placement for both comms and jamming.

**Prior art, placement optimisation (v2.1, read 30 Nov 2026).** Barretto and Silva, Telecommunication Systems 2026 ([doi](https://doi.org/10.1007/s11235-025-01389-6)), place TETRA base stations for public safety and defence with PSO: each particle carries latitude, longitude and an on or off flag per station, and the fitness weighs coverage of a reception-point grid against the number of stations. Over 290 km2 in Bahia, two of a maximum three stations reached 90.5 percent coverage at a -70 dBm threshold; PSO gave more consistent results than a GA. They chose Okumura-Hata after a 100-point measurement campaign (mean absolute error 13.65 dB, the best of three models). Limits for our use: static coverage only, no interference, jamming, redundancy or weather, a single weighted objective, and hours per run. It supports the approach in OPT-014 to OPT-018 and shows the need for measured calibration (RF-022). The paper also notes that common planning tools (Radio Mobile, Tower Coverage, Celplan) predict coverage but do not return optimal positions.

**Prior art, checked (v1.0).** CloudRF already offers terrain-aware RF planning through an API, J/S (jam-to-signal) mapping, Monte Carlo runs and MANET planning ([interference analysis](https://cloudrf.com/interference-analysis/), [supported technologies](https://cloudrf.com/supported-technologies/)). The RF-planning half exists. The unclaimed part is the closed loop: moving, escalating drone threats, a defended mission, a generative layout optimiser with power constraints, and a vendor-neutral control layer. The generative-design model is [VU.CITY](http://VU.CITY) SiteSolve ([SiteSolve](https://www.vu.city/sitesolve)). The open-architecture push is real: MORA decomposes monolithic RF systems into shared devices with open interfaces to break vendor lock-in ([MORA v2.5](https://govtribe.com/file/government-file/fy22c5isrcmoss-mora-specification-v2-dot-5-20221221-final-dist-a-approved-23-1003-dot-pdf)).

## 2. Stakeholders

| Stakeholder | Needs to see | Influence |
| --- | --- | --- |
| Seb and team | scope that fits each phase | high |
| EW planners (target users) | trusted, explainable results, assumptions on screen | indirect |
| Disaster-relief comms teams (target users) | fast placements under power, height and access limits; robust across scenarios; runs offline | indirect |
| Autonomy teams (target users) | plug in their own stack; repeatable scenarios; honest comms degradation | indirect |
| Regulator (UK) | simulation only, no emission | constraint |
| Hackathon judges (v1.0) | working loop live, honest limits | past |

## 3. Objectives and measures

All thresholds are proposals for Seb to confirm; none is measured.

| Need | Objective | MOE | Threshold | Goal |
| --- | --- | --- | --- | --- |
| Plan a layout on real terrain | place nodes with N antennas each and see J/S per drone link | J/S map from a real DEM | in the demo | updates within 1 s of a move |
| Power the layout | supply nodes from map power stations, generators or batteries | unmet draw shown, endurance vs mission | in the demo | optimiser-aware |
| Test against drones | waves at rising levels | P(protect) with interval; breaking level | 3 levels | 8 levels |
| Defend a mission | convoy along a road | exposure windows | 1 route | escort nodes |
| Trade off | optimiser returns a Pareto set | 3 objectives linked to the map | 3 | 5 |
| Integrate vendors | one control surface over differently configured systems | 2 simulated vendors | 2 | press go with confirm |
| Keep blue connected | comms coverage and redundancy for blue vehicles and command posts | comms availability; k to critical locations | coverage map and SINR in P1 | k of 2 to every critical location |
| Close the RF-to-autonomy loop | link quality changes vehicle behaviour | cause chain in the event log | one blue UAV in P2 | autonomy team stack in P4 |
| Compare scenarios | baseline and variants, reproducible | experiment rerun matches | 2 variants | ensemble of 6 conditions |
| Work in the field | offline, CPU only, packaged | install and run with no network | P5 | fidelity fallback under load |

## 4. Options and decision

| # | Option | Distinguishing factor |
| --- | --- | --- |
| 0 | Do nothing; slides only | no build |
| 1 | Full scope | breadth |
| 2 | Thin vertical slice, own RF physics, MuJoCo as the 3D and physics base | owned core, narrow |
| 3 | Thin slice, RF effect from the CloudRF API | bought physics, narrow |

Criteria and weights were fixed before scoring: demo credibility 0.25, physics defensibility 0.20, low effort 0.25, differentiation 0.15, ownership of the core 0.15. Scores are my judgement, not measurements; totals were computed in a script. Weighted totals: option 0 = 3.0, option 1 = 4.3, option 2 = 6.3, option 3 = 5.1. Option 3 overtakes option 2 if the physics weight rises above about 0.35. The ranking is moderately robust, not strongly so. **Selected: option 2**, with CloudRF as an optional external reference for one scenario. Note: I relabelled the criteria after scoring, so treat the ranking as indicative.

**v2.0 note.** The scoring was for a one-day build and was not redone. Option 2 (own RF core, thin slice) is still the path the code follows. For the wider scope the build-versus-integrate rule changes the shape of option 2: build natively the planning application, orchestrator, shared environment model, scenario management and optimisation workflow; integrate MuJoCo, Gazebo, PX4, Sionna RT, ns-3 and GDAL behind adapters rather than writing new physics, ray tracing or network simulators (chat). A re-score is worth doing if Seb wants a recorded basis for the product decision.

## 5. Feasibility

**5.1 Technical (Medium).** Buildable by a small team plus agents for a thin slice. Facts checked:

- MuJoCo supports height-field terrain ([XML reference](https://mujoco.readthedocs.io/en/latest/XMLreference.html)) and has no RF model, so the RF layer is custom regardless of language. It is Apache 2.0 licensed ([licence](https://github.com/google-deepmind/mujoco/blob/main/LICENSE)).
- MuJoCo is the 3D world and physics base so that other autonomous vehicle types can be added later through a platform registry.
- Rust wrapper `mujoco-rs` 7.1.0 binds MuJoCo 3.17.0 (minimum Rust 1.95), with a native viewer and an egui layer ([crates.io](https://crates.io/crates/mujoco-rs)). Per its install guide, the viewer on macOS needs a patched glutin, and offscreen rendering is only truly available on Linux with a suitable driver ([install guide](https://mujoco-rs.readthedocs.io/en/latest/installation.html), [docs.rs](https://docs.rs/mujoco-rs/latest/mujoco_rs/)).
- A mirror of the MJCF docs (MotrixSim, not MuJoCo) states a height field has a 50-contact limit per geom and does not collide with other height fields or planes ([mirror](https://motrixsim.readthedocs.io/en/latest/user_guide/getting_started/mjcf_reference.html)). Verify against MuJoCo's own docs.
- Terrain: Copernicus GLO-30, a 30 m digital surface model that includes buildings and vegetation ([AWS registry](https://registry.opendata.aws/copernicus-dem/)).
- **Critical open point: Docker and the viewer.** Docker is wanted for multi-platform use, and the 3D interface is the MuJoCo viewer, a native OpenGL window. My understanding (not checked here) is that showing a GUI from a container works readily on Linux and is awkward on macOS and Windows. Plan: the container is the reproducible build and headless environment (tests, optimiser, benchmarks); the viewer path per OS is proven in P1 (ENV-002); the field build does not use Docker (T2 revised). See the architecture page.
- Second unknown: whether a J/S heatmap can be drawn inside the MuJoCo viewer. Fallback: the 2D map mode is an egui canvas that draws terrain shading and the heatmap, with the MuJoCo viewer as the 3D view.
- **v2.0 (chat, not re-checked).** MuJoCo is a physics engine; Gazebo Harmonic is a fuller robotics environment with sensors, plugins and ROS 2 integration; PX4 provides SITL and HITL with a real flight stack. Sionna RT is GPU-accelerated, differentiable ray tracing with reflection, diffraction and transmission. ns-3 models packets, routing, congestion and protocols. None is Rust-native; each runs out of process behind an adapter. GeoRust provides geometry, spatial indexing and bindings to GDAL, PROJ and GEOS.
- **v2.0 hardest parts.** (1) Synchronising engines that run at very different rates; answered by one clock and a multi-rate discrete-event scheduler. (2) RF cost at high fidelity; answered by fidelity modes, caching and coarse-to-fine evaluation (screen 500 layouts cheaply, ray-trace the best 10). (3) Model accuracy; answered by calibration against measured data and a validation record per model. Simulation fidelity is not visual realism.

- **v2.4 technical points (not re-checked).** (1) Bundling PostgreSQL with PostGIS and TimescaleDB is the largest packaging task. Windows is the easier target: official Windows builds exist for TimescaleDB and PostGIS, to be confirmed in ADR-0008. (2) TimescaleDB's compression and continuous aggregates are under the Timescale License rather than Apache 2.0; bundling inside an application is believed to be allowed, offering a hosted database service is not; confirm before relying on those features. (3) JSBSim is LGPL-2.1, so link dynamically. Its multirotor record is thinner than its fixed-wing record. (4) `wgpu` reaches Intel and AMD integrated graphics through DirectX 12 on Windows and Vulkan on Linux; the integrated GPU is shared with the 3D view. (5) Full traces grow fast: for example 50 entities at 10 Hz for 600 s is 300,000 rows per run, and 1,000 samples x 30 trials is about 9 billion rows, so recording levels (STO-005) and compression matter.

**5.2 Operational.** Field laptop (v2.4: Windows first, performant business laptop, CPU and integrated GPU only), every mode on the CPU, offline from a packaged project, no Docker or other container runtime, no administrator rights.
**5.3 Cost.** Near zero in cash. His time is the cost. Commercial tools (HTZ, Wireless InSite) are references, not dependencies.
**5.4 Schedule.** Five product phases, each closed by an acceptance scenario (architecture section 10): P1 geospatial planning and placement; P2 dynamic simulation; P3 optimisation and scenario comparison; P4 engineering and evaluation platform; P5 field deployment. The v1.0 gates map onto them. Durations are not estimated. Do not build all engines at once; build around one complete use case (DRM-0900) and add engines once the simulation contract is stable.
**5.5 Resource.** Hours unknown. Reviewers are the gap: EW and drone behaviour (as v1.0), plus RF propagation and link modelling, and measured RF and vehicle data for calibration (open item M1). Until then results are labelled indicative.
**5.6 Legal.** Using apparatus to interfere with wireless telegraphy is an offence under section 68 of the Wireless Telegraphy Act 2006 ([legislation.gov.uk](https://www.legislation.gov.uk/ukpga/2006/36/section/68)); Ofcom does not authorise jammers ([Ofcom](https://www.ofcom.org.uk/spectrum/radio-equipment/radio-spectrum-and-the-law)). This project is simulation only. Licence review (data, imagery, the Rust wrapper, attribution wording, Steam content rules) is deferred at Seb's instruction.
**5.7 Market.** Unproven; no demand evidence gathered.
**5.8 Strategic fit.** Fits his interest in where to exercise autonomous systems and controls. The disaster-relief framing widens the audience beyond defence (relief organisations, autonomy teams, comms equipment makers) without dropping EW. Unpaid early-stage work: it earns only if it converts into a role, a customer or a conversation.

## 6. Agent offload and people

Build is expected to be mostly agent-written (his stated approach). The offload ratio is an estimate, not demonstrated. Human-only residue: specification, review of the RF, link, weather and power models, drone and threat parameter sanity, integration debugging with external engines, calibration against measured data, phase acceptance runs. The chat suggested equipping the coding agent with domain skills (RF propagation, radio network planning, geospatial, simulation architecture, validation) and an ADR habit; worth doing before P2. Autonomy level L1 to L2 (agent writes, he reviews each merge). Quiet-failure guard: oracle tests (requirements section 23) run on every build in the container. No hire is justified. The real gaps are reviewers for EW and drone behaviour and for RF and link models.

## 7. Risks

| ID | Risk | L | C | Mitigation |
| --- | --- | --- | --- | --- |
| R1 | RF model not credible to an EW or RF expert | M | H | model card on screen, oracle tests, ITU-R models, reviewer |
| R2 | MuJoCo viewer or overlay does not work on a supported OS | M | H | per-OS check in P1; egui 2D fallback; headless recording |
| R3 | Scope creep | H | H | tiers and phases fixed in the requirements; one reference use case (DRM-0900); engines added only after the contract is stable |
| R4 | Optimiser overfits one threat set or one weather state | M | M | evaluate across levels and a scenario ensemble; breaking level and worst case as objectives |
| R5 | Phase acceptance run fails | M | H | offline cache, one-command start, run twice from a clean checkout |
| R6 | Read as operational advice | L | H | indicative banner, assumptions shown |
| R8 | Unjammable drones undermine the pitch | M | M | include them; report the residual honestly |
| R9 | Dual use of real-site play (stretch) | M | H | generic threats and parameters; location policy; review before release |
| R10 | Player location data identifies a home (stretch) | M | H | opt-in, coarsened location, resettable ID, deletion |
| R11 | Retail layer swallows the project (stretch) | H | M | keep S or F; hooks only; demand test first |
| R12 | Valve rejects on content grounds (stretch) | L | H | read Valve rules before the retail build |
| R13 | Docker cannot show the viewer on macOS or Windows | M | M | closed in v2.4: no container in any delivered path (D16) |
| R17 | Engine synchronisation errors (rates, ordering) give wrong or non-repeatable results | M | H | one clock, multi-rate discrete-event scheduler, deterministic ordering, V-21 |
| R18 | High-fidelity RF too slow for planning on field hardware | H | M | fidelity modes, caching by inputs, coarse-to-fine, GPU optional only |
| R19 | Integration complexity: autonomy teams use different stacks | H | M | stable adapter interfaces at three integration levels; ROS 2 and MAVLink first |
| R20 | Field hardware cannot run detailed simulation | M | M | Planning mode CPU-only; resource monitor and fallback (NFR-005) |
| R21 | Backends disagree (MuJoCo vs Gazebo vs PX4) and results depend on the backend | M | M | calibration status per registry entry; report backend in every record |
| R22 | Fratricide modelled wrongly, so combined layouts look better than they are | M | H | V-18 oracle; blue receivers are first-class; report it in every metric set |
| R23 | Relief teams act on indicative results | L | H | banner, model card, fidelity mode and validation status on every output |
| R24 | Bundled PostgreSQL, PostGIS and TimescaleDB is hard to build, ship or start on Windows or Linux (v2.4) | M | H | spike in P1 on both OSes; per-user process, no service; DuckDB with GeoParquet recorded as the fallback (ADR-0008) |
| R25 | Managed corporate Windows blocks the local database or worker processes (antivirus, firewall, application control) (v2.4) | M | H | loopback only, signed binaries, no admin rights; test on a managed laptop early (V-36) |
| R26 | Full traces fill the disk or slow queries (v2.4) | M | M | recording levels (STO-005), compression, deletion, storage report (STO-008) |
| R27 | Native Rust propagation is not realistic enough, and realism is the core value (v2.4) | M | H | P.1812 or ITM with oracle tests; RF-022 calibration; Sionna RT as a future reference |
| R28 | Laptops throttle on heat or battery during long batches, so benchmarks and run times mislead (v2.4) | H | M | benchmarks on mains in best-performance mode, throttling recorded (NFR-009); CPU budget (SIM-018) |
| R29 | Integrated GPU compute disagrees with the CPU or starves the 3D view (v2.4) | M | M | CPU is the reference; tolerance test (V-41); GPU off in batch by default |
| R30 | Native flight models too simple for credible link behaviour in manoeuvres (v2.4) | M | M | attitude from the native models drives antenna gain; JSBSim at Engineering fidelity later; state limits on the model card |
| R31 | Receiving RF software misreads heights or units in the placement export (v2.4) | M | M | ellipsoidal Z plus explicit AGL and AMSL properties; unit-suffixed property names; test against the named tool once chosen (X1) |
| Fact behind R8: fibre-optic FPV drones have no radio link to jam ([Atlantic Council](https://www.atlanticcouncil.org/blogs/ukrainealert/fiber-optics-drones-have-emerged-as-critical-kit-for-both-russia-and-ukraine/), [TWZ](https://www.twz.com/news-features/inside-ukraines-fiber-optic-drone-war)). |  |  |  |  |

## 8. Kill criteria

- If the MuJoCo viewer cannot display terrain on a supported OS, fall back to an egui 2D map with headless MuJoCo on that OS.
- Do not present any result if the worked J/S, SINR or rain oracle tests fail.
- Re-scope P2 if the RF-to-autonomy loop (blue link loss changing vehicle behaviour, DRM-0900) cannot be shown with native models before external engines are added.
- Re-scope P4 if no external engine can be connected through the simulation contract without core changes; the contract is then wrong.
- Stop adding engines if Planning mode on a field laptop cannot screen a layout fast enough for the optimiser (threshold set at the first benchmark, NFR-003).
- (v2.4) If the bundled PostgreSQL with PostGIS and TimescaleDB cannot be installed and started without administrator rights on Windows by the end of P1, revisit ADR-0008 (fallback: DuckDB with GeoParquet).
- (v1.0, retired) organiser rules and G1 deadline.

## 9. Verdict

| Verdict | Confidence | Offload ratio | First hire | Date |
| --- | --- | --- | --- | --- |
| Go | Medium | not demonstrated | none | 2026-11-28 |
| Go, wider scope (Seb), not re-scored | Medium for P1 to P3; Low for P4 to P5 until the simulation contract and one external adapter are proven | not demonstrated | none; RF and drone reviewers needed | 2026-11-30 |

## 10. Stretch: a game on Steam with consented data gathering

Not part of the Go. Facts checked: Steam Direct costs 100 USD per app, non-refundable but recoupable after 1,000 USD adjusted gross revenue ([fee](https://partner.steamgames.com/doc/gettingstarted/appfee)); Valve reviews the store page and build and requires disclosure of EULA, third-party accounts and anti-cheat ([review process](https://partner.steamgames.com/doc/store/review_process)). Not checked: Valve's content rules for a defence-themed game, data-protection duties for player data, and demand. Player data records how people play a model, not real RF performance; its honest uses are design priors, hard scenarios, and training or checking the optimiser and allocator. Recommendation: decide after Phase 5, build only the cheap hooks now (architecture A10 to A14), run a demand test, and complete legal and data-protection review before any release or any collection from other people.

## 10b. Learning on top (PufferLib)

Seb's requirement (28 Nov 2026): attack and defence strategies playable by both teams, RL models trainable on top, compatible with [puffer.ai](http://puffer.ai). Facts checked: PufferLib is an RL library whose native environments are C code writing into contiguous buffers shared across thousands of instances, with no allocation after initialisation, and it supports Gymnasium and PettingZoo through compatibility layers; it is MIT licensed ([docs](https://puffer.ai/docs.html), [2.0 release](https://puffer.ai/blog/2.0/), [stack](https://puffer.ai/blog/stack/)). The design consequence is a fixed-size environment interface with caller-supplied buffers behind a C ABI, built as thin hooks in P3 and trained on in P4 (requirements section 21, architecture section 9). **Honest limit:** Ocean environments are simple C running millions of steps per second; ours includes MuJoCo, terrain line of sight and power checks and will be far slower, so a Batch fidelity mode is part of the design and no speed is claimed before the benchmark. Training is stretch and is not part of the Go.
New risks. R14: learned attack policies encode how to defeat defences (mitigation: generic parameters, no red policies tied to real locations published). R15: sim-to-sim gap between the fast and full tiers makes trained policies look better than they are (mitigation: report the gap, validate on the full tier). R16: reward design lets the red team find a degenerate exploit, such as always sending drones jamming cannot stop (mitigation: budgets that price each autonomy level, and reporting RF-immune leakage separately).

## 11. Next step

(v1.0, done per the README) Gate G0: toolchain builds, a MuJoCo height field from a real DEM tile shows, one drone follows a path.

**v2.0 next step.** Before more code: write ADRs for the three decisions the chat said to settle first, namely the simulation contract (C1), the fidelity strategy (C2) and the extension interface (C3), and confirm the revised D1 and T2. Then finish P1 by adding comms antennas, SINR and comms coverage maps (RF-013, JAM-013), and build toward the reference scenario DRM-0900.

## 12. Evidence

v1.0 links were fetched on 28 Nov 2026. v2.0 additions come from a research chat of 30 Nov 2026 and were not re-fetched; they are marked where used. v2.4 additions come from the session of 1 Dec 2026 and were not re-fetched. Matrix scores are judgement. Worked J/S examples are on the requirements page. Status: v2.4, 1 Dec 2026.