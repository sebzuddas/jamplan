-- RF analysis bands defined by the user (custom frequency ranges), per project.
CREATE TABLE rf_band (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id  uuid NOT NULL REFERENCES project(id) ON DELETE CASCADE,
    name        text NOT NULL,
    lo_mhz      double precision NOT NULL,
    hi_mhz      double precision NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (lo_mhz > 0 AND hi_mhz > lo_mhz)
);
CREATE INDEX rf_band_project ON rf_band (project_id);

-- Mission layers: areas of interest (need coverage) and important assets (to protect). Both may
-- carry a buffer distance: a keep-out zone where RF nodes cannot be placed.
ALTER TABLE user_layer DROP CONSTRAINT user_layer_kind_check;
ALTER TABLE user_layer ADD CONSTRAINT user_layer_kind_check CHECK (kind IN ('drawn', 'imported', 'aoi', 'asset'));
ALTER TABLE user_layer ADD COLUMN buffer_m double precision NOT NULL DEFAULT 0 CHECK (buffer_m >= 0 AND buffer_m <= 10000);
