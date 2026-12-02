-- ADR-0008: TimescaleDB alongside PostGIS for run time series (STO-004). Hypertables come in
-- later migrations; this only enables the extension.
CREATE EXTENSION IF NOT EXISTS timescaledb;
