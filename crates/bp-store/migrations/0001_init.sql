-- Local geodata cache (ADR-0002). Everything is WGS84 (EPSG:4326) unless stated.
CREATE EXTENSION IF NOT EXISTS postgis;
CREATE EXTENSION IF NOT EXISTS postgis_raster;

CREATE TABLE project (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name        text NOT NULL,
    center      geometry(Point, 4326) NOT NULL,
    extent      geometry(Polygon, 4326) NOT NULL,
    extent_km   double precision NOT NULL CHECK (extent_km > 0 AND extent_km <= 20),
    created_at  timestamptz NOT NULL DEFAULT now()
);

-- Raster XYZ tiles: fetched (basemap) or derived (terrarium DEM, imagery).
CREATE TABLE tile_cache (
    layer         text     NOT NULL,
    z             smallint NOT NULL,
    x             integer  NOT NULL,
    y             integer  NOT NULL,
    bytes         bytea    NOT NULL,
    content_type  text     NOT NULL,
    source        text     NOT NULL,
    fetched_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (layer, z, x, y)
);

-- Source rasters clipped to a project: dem (surface model), canopy, imagery.
CREATE TABLE raster_layer (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id   uuid NOT NULL REFERENCES project(id) ON DELETE CASCADE,
    kind         text NOT NULL CHECK (kind IN ('dem', 'canopy', 'imagery')),
    source       text NOT NULL,
    acquired_at  timestamptz,
    resolution_m double precision,
    rast         raster NOT NULL
);
CREATE INDEX raster_layer_project_kind ON raster_layer (project_id, kind);

-- OSM vectors. height_m feeds the RF clutter model; height_estimated flags non-surveyed heights.
CREATE TABLE osm_feature (
    id                bigserial PRIMARY KEY,
    project_id        uuid NOT NULL REFERENCES project(id) ON DELETE CASCADE,
    osm_id            text NOT NULL,
    kind              text NOT NULL CHECK (kind IN ('road', 'building', 'power')),
    geom              geometry(Geometry, 4326) NOT NULL,
    tags              jsonb NOT NULL DEFAULT '{}',
    height_m          double precision,
    height_estimated  boolean NOT NULL DEFAULT false,
    UNIQUE (project_id, osm_id)
);
CREATE INDEX osm_feature_geom ON osm_feature USING gist (geom);

CREATE TABLE fetch_log (
    id          bigserial PRIMARY KEY,
    project_id  uuid REFERENCES project(id) ON DELETE CASCADE,
    layer       text NOT NULL,
    status      text NOT NULL CHECK (status IN ('started', 'done', 'failed')),
    error       text,
    at          timestamptz NOT NULL DEFAULT now()
);
