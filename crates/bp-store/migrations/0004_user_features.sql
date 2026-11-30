-- Vector features the user digitises on the map: points, lines and areas.
CREATE TABLE user_feature (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id  uuid NOT NULL REFERENCES project(id) ON DELETE CASCADE,
    kind        text NOT NULL CHECK (kind IN ('point', 'line', 'area')),
    name        text NOT NULL DEFAULT '',
    geom        geometry(Geometry, 4326) NOT NULL,
    properties  jsonb NOT NULL DEFAULT '{}',
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT user_feature_geom_matches_kind CHECK (
        (kind = 'point' AND GeometryType(geom) = 'POINT') OR
        (kind = 'line'  AND GeometryType(geom) = 'LINESTRING') OR
        (kind = 'area'  AND GeometryType(geom) = 'POLYGON'))
);
CREATE INDEX user_feature_project ON user_feature (project_id);
CREATE INDEX user_feature_geom ON user_feature USING gist (geom);
