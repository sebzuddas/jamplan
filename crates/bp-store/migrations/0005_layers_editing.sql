-- S2b: layer tree, user layers (drawn and imported), editable OSM features.

-- Layer tree state per project (visibility, opacity, order, collapsed groups), owned by the UI.
ALTER TABLE project ADD COLUMN layer_state jsonb NOT NULL DEFAULT '{}';

-- User edits to OSM features survive a re-fetch.
ALTER TABLE osm_feature ADD COLUMN edited boolean NOT NULL DEFAULT false;

-- A user layer holds user features: one per drawn feature, one per imported file layer.
CREATE TABLE user_layer (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id  uuid NOT NULL REFERENCES project(id) ON DELETE CASCADE,
    name        text NOT NULL,
    kind        text NOT NULL CHECK (kind IN ('drawn', 'imported')),
    source      text,
    visible     boolean NOT NULL DEFAULT true,
    opacity     double precision NOT NULL DEFAULT 1 CHECK (opacity BETWEEN 0 AND 1),
    sort        integer NOT NULL DEFAULT 0,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX user_layer_project ON user_layer (project_id);

ALTER TABLE user_feature ADD COLUMN layer_id uuid REFERENCES user_layer(id) ON DELETE CASCADE;

-- Existing drawn features each become their own layer.
WITH made AS (
    INSERT INTO user_layer (id, project_id, name, kind, sort)
    SELECT id, project_id, CASE WHEN name = '' THEN initcap(kind) ELSE name END, 'drawn',
           row_number() OVER (PARTITION BY project_id ORDER BY created_at)
    FROM user_feature
    RETURNING id
)
UPDATE user_feature f SET layer_id = f.id FROM made WHERE made.id = f.id;
ALTER TABLE user_feature ALTER COLUMN layer_id SET NOT NULL;
CREATE INDEX user_feature_layer ON user_feature (layer_id);

-- Imported data may be multi-part.
ALTER TABLE user_feature DROP CONSTRAINT user_feature_geom_matches_kind;
ALTER TABLE user_feature ADD CONSTRAINT user_feature_geom_matches_kind CHECK (
    (kind = 'point' AND GeometryType(geom) IN ('POINT', 'MULTIPOINT')) OR
    (kind = 'line'  AND GeometryType(geom) IN ('LINESTRING', 'MULTILINESTRING')) OR
    (kind = 'area'  AND GeometryType(geom) IN ('POLYGON', 'MULTIPOLYGON')));
