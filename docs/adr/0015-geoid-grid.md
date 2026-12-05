# ADR-0015: EGM2008 geoid grid fetched once, cached, and clipped per project

**Status:** Accepted, 4 Dec 2026 (Seb). Requirements: INT-012, STO-003, V-40; architecture A37, decision D21. Amends the "bundled" wording of A37 and of ADR-0010 for the geoid grid only.

## Context

INT-012 requires every GeoJSON export to carry Z as height above the WGS84 ellipsoid, with `height_agl_m` and `height_amsl_m` as properties and EGM2008 named as the vertical datum. GLO-30 terrain heights are relative to the EGM2008 geoid, so an ellipsoidal height needs the geoid undulation N at the point: h = H + N. The export must work offline, and V-40 asks for Z within 0.1 m of an independent EGM2008 computation. INT-006 requires an ADR before adopting a new data dependency.

## Options considered

1. **Bundle a global grid in the installer** (as A37 and ADR-0010 said). The 2.5′ grid is about 80 MB as a compressed GeoTIFF; a 5′ or 15′ grid is smaller but its interpolation error can exceed 0.1 m in rough terrain.
2. **Fetch the 2.5′ grid once, cache it and clip it into each project when the terrain loads.** Like GLO-30: online once, offline afterwards.
3. **Defer Z** and export heights above ground and sea level only. Non-compliant with INT-012.

## Decision

Option 2.

- **Source:** EGM2008 2.5′ grid of geoid undulations from the US National Geospatial-Intelligence Agency (NGA), as the GeoTIFF published by the PROJ project: `https://cdn.proj.org/us_nga_egm08_25.tif`.
  - 80,585,622 bytes, served with byte ranges.
  - 8640 × 4321 float32 cells, one band, pixel-centred on the 2.5′ nodes, extent −180.02° to 179.98°, −90.02° to 90.02°.
  - `BP_GEOID_URL` overrides the source. Like every download, it goes through `bp-net` only (A12).
- **Cache:** the file is stored once per install in the store's `source_file` table (as GLO-30 tiles are) and never fetched again.
- **Per project:** when the terrain loads, PostGIS's GDAL decodes the grid. It is clipped to the DEM extent plus 0.1° and stored as a `raster_layer` of kind `geoid` (migration 0014). `Store::geoid_undulation` interpolates bilinearly (`ST_Value(…, 'bilinear')`).
- **No new code dependency:** decoding reuses the PostGIS raster and GDAL path already used for GLO-30 (ADR-0002, ADR-0008).

## Licence, maintenance, offline

- **Licence:** NGA publishes EGM2008 as public domain. The PROJ packaging of NGA grids is described by PROJ-data as public domain too (not re-checked: confirm in the PROJ-data README before release).
- **Maintenance:** EGM2008 is a fixed model; the file has not changed since January 2020. If the CDN disappears, NGA's own distribution of the same grid can be converted once and served from `BP_GEOID_URL`.
- **Offline:** offline once cached. A project whose terrain was loaded before this ADR has no geoid raster until its terrain is reloaded. Export then says so instead of writing a wrong Z.

## Consequences

- First terrain load on a new install downloads about 80 MB more, once. Decoding the global grid in PostGIS takes about 2 to 3 s and roughly 150 MB of database memory per clip.
- The installer stays smaller. A later installer may pre-seed `source_file` with the grid for machines that never go online, which would restore the A37 "bundled" behaviour without changing code.
- V-40's independent check is still to do. It needs reference undulations computed outside this code (NGA's interpolation program or GeographicLib `GeoidEval` with egm2008-2_5); values must not be taken from memory.
