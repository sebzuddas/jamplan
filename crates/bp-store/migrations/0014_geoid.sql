-- EGM2008 geoid undulation (INT-012, A37, ADR-0015): the global 2.5' grid is fetched once into
-- source_file and clipped into each project as a raster layer of kind 'geoid', so heights above
-- the WGS84 ellipsoid can be computed offline: h = H (above EGM2008, as GLO-30) + N.
ALTER TABLE raster_layer DROP CONSTRAINT raster_layer_kind_check;
ALTER TABLE raster_layer ADD CONSTRAINT raster_layer_kind_check CHECK (kind IN ('dem', 'canopy', 'imagery', 'geoid'));
