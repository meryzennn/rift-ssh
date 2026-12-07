CREATE TABLE vault_meta (
    id                      INTEGER PRIMARY KEY CHECK (id = 1),
    schema_version          INTEGER NOT NULL,
    kdf_algorithm           TEXT NOT NULL DEFAULT 'argon2id',
    kdf_params_json         TEXT NOT NULL,
    kdf_salt                BLOB NOT NULL,
    encrypted_dek           BLOB NOT NULL,
    biometric_encrypted_dek BLOB,
    vault_id                TEXT NOT NULL,
    created_at              INTEGER NOT NULL,
    updated_at              INTEGER NOT NULL
);

CREATE TABLE groups (
    id              TEXT PRIMARY KEY,
    parent_id       TEXT REFERENCES groups(id) ON DELETE SET NULL,
    name            TEXT NOT NULL,
    icon            TEXT,
    color           TEXT,
    sort_order      INTEGER NOT NULL DEFAULT 0,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE ssh_keys (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    key_type        TEXT NOT NULL,
    public_key      TEXT NOT NULL,
    fingerprint     TEXT NOT NULL,
    private_key_enc BLOB,
    passphrase_enc  BLOB,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE hosts (
    id              TEXT PRIMARY KEY,
    group_id        TEXT REFERENCES groups(id) ON DELETE SET NULL,
    label           TEXT NOT NULL,
    protocol        TEXT NOT NULL DEFAULT 'ssh',
    hostname        TEXT NOT NULL,
    port            INTEGER NOT NULL DEFAULT 22,
    username        TEXT,
    auth_method     TEXT NOT NULL DEFAULT 'key',
    ssh_key_id      TEXT REFERENCES ssh_keys(id) ON DELETE SET NULL,
    password_enc    BLOB,
    jump_host_id    TEXT REFERENCES hosts(id) ON DELETE SET NULL,
    agent_forward   INTEGER NOT NULL DEFAULT 0,
    environment     TEXT NOT NULL DEFAULT 'dev',
    tags_json       TEXT NOT NULL DEFAULT '[]',
    theme_override  TEXT,
    hud_enabled     INTEGER NOT NULL DEFAULT 1,
    notes_enc       BLOB,
    extra_cfg_json  TEXT NOT NULL DEFAULT '{}',
    last_used_at    INTEGER,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE port_forwards (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    host_id         TEXT NOT NULL REFERENCES hosts(id) ON DELETE CASCADE,
    forward_type    TEXT NOT NULL,
    bind_address    TEXT NOT NULL DEFAULT '127.0.0.1',
    bind_port       INTEGER NOT NULL,
    target_host     TEXT,
    target_port     INTEGER,
    auto_start      INTEGER NOT NULL DEFAULT 0,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE snippets (
    id               TEXT PRIMARY KEY,
    folder           TEXT,
    name             TEXT NOT NULL,
    description      TEXT,
    command_body_enc BLOB NOT NULL,
    tags_json        TEXT NOT NULL DEFAULT '[]',
    updated_at       INTEGER NOT NULL
);

CREATE TABLE known_hosts (
    id              TEXT PRIMARY KEY,
    hostname        TEXT NOT NULL,
    port            INTEGER NOT NULL,
    key_algorithm   TEXT NOT NULL,
    fingerprint     TEXT NOT NULL,
    public_key_b64  TEXT NOT NULL,
    first_seen_at   INTEGER NOT NULL,
    last_seen_at    INTEGER NOT NULL,
    UNIQUE(hostname, port, key_algorithm)
);

CREATE VIRTUAL TABLE command_history USING fts5(
    command,
    host_id UNINDEXED,
    executed_at UNINDEXED
);

CREATE TABLE tombstones (
    entity_type     TEXT NOT NULL,
    entity_id       TEXT NOT NULL,
    deleted_at      INTEGER NOT NULL,
    PRIMARY KEY (entity_type, entity_id)
);

CREATE TABLE sync_state (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    provider        TEXT NOT NULL,
    config_enc      BLOB,
    last_sync_at    INTEGER,
    last_revision   TEXT
);
