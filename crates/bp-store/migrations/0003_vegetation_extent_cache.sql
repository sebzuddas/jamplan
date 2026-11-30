-- Vegetation from OSM (woods, forest, scrub, tree rows, single trees) as clutter for RF.
ALTER TABLE osm_feature DROP CONSTRAINT osm_feature_kind_check;
ALTER TABLE osm_feature ADD CONSTRAINT osm_feature_kind_check CHECK (kind IN ('road', 'building', 'power', 'vegetation'));

-- Resizable, rectangular extents up to 25 km a side (Seb, 30 Nov 2026; MAP-001 said 20 km).
ALTER TABLE project DROP CONSTRAINT project_extent_km_check;
ALTER TABLE project ADD CONSTRAINT project_extent_km_check CHECK (extent_km > 0 AND extent_km <= 25);
ALTER TABLE project ADD COLUMN width_km double precision;
ALTER TABLE project ADD COLUMN height_km double precision;
UPDATE project SET width_km = extent_km, height_km = extent_km;
ALTER TABLE project ALTER COLUMN width_km SET NOT NULL, ALTER COLUMN height_km SET NOT NULL;

-- Downloaded source files (GLO-30 tiles, ~30 MB each), so a resized or new site in the same
-- area does not download them again.
CREATE TABLE source_file (
    url         text PRIMARY KEY,
    bytes       bytea NOT NULL,
    fetched_at  timestamptz NOT NULL DEFAULT now()
);
