-- S4: RF nodes. The node specification (platform, height, power, radios) is a bp-world Node
-- serialised as JSON; the orchestrator validates it before every write.
CREATE TABLE rf_node (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id  uuid NOT NULL REFERENCES project(id) ON DELETE CASCADE,
    name        text NOT NULL,
    archetype   text,
    geom        geometry(Point, 4326) NOT NULL,
    spec        jsonb NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX rf_node_project ON rf_node (project_id);
