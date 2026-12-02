-- Keep-out zones are stored per mission feature so the user can edit them. A zone is generated
-- from the feature grown by its layer's buffer (geodesic) and regenerated when the buffer or the
-- feature changes, unless the user has edited it (keepout_edited).
ALTER TABLE user_feature ADD COLUMN keepout geometry(MultiPolygon, 4326);
ALTER TABLE user_feature ADD COLUMN keepout_edited boolean NOT NULL DEFAULT false;
CREATE INDEX user_feature_keepout ON user_feature USING gist (keepout);

UPDATE user_feature f
SET keepout = ST_Multi(ST_Buffer(f.geom::geography, l.buffer_m)::geometry)
FROM user_layer l
WHERE l.id = f.layer_id AND l.kind IN ('aoi', 'asset') AND l.buffer_m > 0;
