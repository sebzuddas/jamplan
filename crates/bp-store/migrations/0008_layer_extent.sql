-- The area each fetched layer covers, so a resized site (or an interrupted fetch) is detected
-- and the layer fetched again.
CREATE TABLE layer_extent (
    project_id  uuid NOT NULL REFERENCES project(id) ON DELETE CASCADE,
    layer       text NOT NULL,
    extent      geometry(Polygon, 4326) NOT NULL,
    fetched_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, layer)
);
