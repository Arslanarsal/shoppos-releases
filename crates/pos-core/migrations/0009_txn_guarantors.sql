CREATE TABLE txn_guarantors (
    id INTEGER PRIMARY KEY,
    txn_id INTEGER NOT NULL REFERENCES txns(id),
    name TEXT NOT NULL DEFAULT '',
    cnic TEXT NOT NULL DEFAULT '',
    phone TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX txn_guarantors_txn ON txn_guarantors(txn_id, id);
CREATE TRIGGER keep_txn_guarantors BEFORE DELETE ON txn_guarantors BEGIN SELECT RAISE(ABORT, 'Saved records cannot be deleted.'); END;
CREATE TRIGGER fixed_txn_guarantors BEFORE UPDATE ON txn_guarantors BEGIN SELECT RAISE(ABORT, 'Saved records cannot be changed.'); END;
