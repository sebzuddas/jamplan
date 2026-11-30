-- S2: the Sentinel-2 scene chosen for a project. Its tiles are cached in tile_cache under
-- layer 's2/<item_id>'. The scene itself is never stored as a raster.
CREATE TABLE imagery_scene (
    project_id     uuid PRIMARY KEY REFERENCES project(id) ON DELETE CASCADE,
    provider       text NOT NULL,
    item_id        text NOT NULL,
    acquired_at    timestamptz NOT NULL,
    cloud_cover    double precision,
    bounds         geometry(Polygon, 4326) NOT NULL,
    tile_template  text NOT NULL,
    chosen_at      timestamptz NOT NULL DEFAULT now()
);
