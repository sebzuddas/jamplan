//! End to end on a real project with nodes, mission layers and a loaded terrain and geoid
//! (opt-in):
//!   BP_DOC_PROJECT=<project id> cargo test -p bp-exp --test e2e -- --ignored --nocapture

use bp_doc::{Document, Properties};
use bp_exp::{doc, sim};
use bp_sim::{Group, Origin, Scenario, SimSettings, Wave};
use bp_store::Store;
use std::sync::atomic::AtomicBool;

fn settings(sites: bool) -> SimSettings {
    let wave = Wave {
        groups: ["fpv-a0", "fpv-a1", "fpv-a4", "fpv-a5", "fw-a2"].iter().map(|p| Group { profile: (*p).into(), count: 1 }).collect(),
        bearings: 3,
        distance_m: 2500.0,
        spacing_s: 5.0,
        origin: if sites { Origin::Sites } else { Origin::Directions },
        ..Wave::default()
    };
    SimSettings { scenario: Scenario { waves: vec![wave], duration_s: 400.0, ..Scenario::default() }, trials: 60, seed: 5, record_trials: 0 }
}

/// Features keyed by kind and name, ids left out (they are new after an import).
fn by_name(d: &Document) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = d
        .features
        .iter()
        .map(|f| {
            let mut j = serde_json::to_value(f).unwrap();
            j.as_object_mut().unwrap().remove("id");
            let kind = j["properties"]["kind"].as_str().unwrap().to_owned();
            (format!("{kind}/{}", f.properties.name()), j.to_string())
        })
        .collect();
    v.sort();
    v
}

#[tokio::test]
#[ignore]
async fn doc_roundtrip_e2e() {
    let project = std::env::var("BP_DOC_PROJECT").expect("set BP_DOC_PROJECT");
    let store = Store::connect(&bp_store::database_url()).await.unwrap();
    let dem = store.load_dem(&project).await.unwrap().expect("DEM");
    let has_sites = store.mission_features(&project).await.unwrap().iter().any(|f| f.kind == "launch");
    let s = settings(has_sites);

    // Export, and read it back as the CLI would.
    let exported = doc::project_doc(&store, &dem, &project, Some(s.clone()), None, false).await.unwrap();
    let text = exported.to_pretty();
    let parsed = Document::parse(&text).unwrap();
    assert_eq!(parsed.canonical_json(), exported.canonical_json(), "parse(export) is the export");
    assert_eq!(parsed.hash(), exported.properties.scenario_hash.clone().unwrap());
    eprintln!("{} features, {} bytes, hash {}", exported.features.len(), text.len(), exported.hash());

    // INT-012: Z = height AMSL + N, height AMSL = ground + antenna AGL.
    for f in &exported.features {
        if let (Properties::RfNode(n), bp_doc::Geometry::Point { coordinates: c }) = (&f.properties, &f.geometry) {
            let at = f.geometry.as_point().unwrap();
            let g = f64::from(dem.sample_extended(at).unwrap());
            let nn = store.geoid_undulation(&project, at).await.unwrap().unwrap();
            assert!((n.height_amsl_m - (g + n.height_agl_m)).abs() < 2e-3, "{}", n.name);
            assert!((c[2] - (n.height_amsl_m + nn)).abs() < 2e-3, "{}", n.name);
            eprintln!("{}: ground {g:.1} + {:.1} m = {:.2} m AMSL, N {nn:.2} → Z {:.2}", n.name, n.height_agl_m, n.height_amsl_m, c[2]);
        }
    }

    // The CLI's inputs (from the document) give the same result as the app's (from the store).
    let run = |inputs: &sim::Inputs| {
        let t = sim::compute(&dem, inputs, &s, &AtomicBool::new(false), &|_| {}).unwrap();
        serde_json::to_value(bp_sim::summarise(&t.into_iter().map(|(_, t)| t).collect::<Vec<_>>())).unwrap()
    };
    let from_store = run(&sim::load_inputs(&store, &project).await.unwrap());
    let from_doc = run(&sim::inputs_from_doc(&parsed).unwrap());
    eprintln!("P(protect) {} (store) vs {} (document)", from_store["p_protect"], from_doc["p_protect"]);
    assert_eq!(from_store, from_doc);

    // SCN-010: import into a scratch project over the same site, export again: the same scenario.
    let p = store.get_project(&project).await.unwrap().unwrap();
    let scratch = store.create_project("roundtrip test", p.center, p.bbox, p.extent_km).await.unwrap();
    sqlx::query("INSERT INTO raster_layer (project_id, kind, source, rast) SELECT $1::uuid, kind, source, rast FROM raster_layer WHERE project_id::text = $2 AND kind = 'geoid'")
        .bind(&scratch.id)
        .bind(&project)
        .execute(store.pool())
        .await
        .unwrap();
    let result = async {
        let imported = doc::import_doc(&store, &scratch.id, &parsed, false, 2000).await?;
        eprintln!("imported {imported:?}");
        let again = doc::project_doc(&store, &dem, &scratch.id, Some(s.clone()), None, false).await?;
        Ok::<_, String>((imported, again))
    }
    .await;
    sqlx::query("DELETE FROM project WHERE id::text = $1").bind(&scratch.id).execute(store.pool()).await.unwrap();
    let (imported, again) = result.unwrap();
    assert_eq!(imported.simulation, Some(s.clone()));
    let (a, b) = (by_name(&exported), by_name(&again));
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x, y);
    }
    assert_eq!(a.len(), b.len());
}
