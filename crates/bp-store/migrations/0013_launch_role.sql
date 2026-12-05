-- Drone launch sites (THR-008): a user layer with the 'launch' role marks where red drones and
-- their operators launch from. It has no keep-out buffer.
ALTER TABLE user_layer DROP CONSTRAINT user_layer_kind_check;
ALTER TABLE user_layer ADD CONSTRAINT user_layer_kind_check CHECK (kind IN ('drawn', 'imported', 'aoi', 'asset', 'launch'));
