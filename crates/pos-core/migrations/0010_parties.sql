CREATE TABLE parties (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    phone TEXT NOT NULL DEFAULT '',
    cnic TEXT NOT NULL DEFAULT '',
    address TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX parties_name ON parties(name COLLATE NOCASE);
CREATE TABLE party_entries (
    id INTEGER PRIMARY KEY,
    party_id INTEGER NOT NULL REFERENCES parties(id),
    business_date TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('gave','got')),
    amount INTEGER NOT NULL CHECK (amount > 0),
    note TEXT NOT NULL DEFAULT '',
    txn_id INTEGER REFERENCES txns(id),
    client_token TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL
);
CREATE INDEX party_entries_party ON party_entries(party_id, business_date, id);
CREATE INDEX party_entries_txn ON party_entries(txn_id);
CREATE TABLE party_reminders (
    id INTEGER PRIMARY KEY,
    party_id INTEGER NOT NULL REFERENCES parties(id),
    due_date TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    done_at TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX party_reminders_due ON party_reminders(done_at, due_date);
CREATE TRIGGER keep_parties BEFORE DELETE ON parties BEGIN SELECT RAISE(ABORT, 'Saved records cannot be deleted.'); END;
CREATE TRIGGER keep_party_entries BEFORE DELETE ON party_entries BEGIN SELECT RAISE(ABORT, 'Saved records cannot be deleted.'); END;
CREATE TRIGGER fixed_party_entries BEFORE UPDATE ON party_entries BEGIN SELECT RAISE(ABORT, 'Saved records cannot be changed. Add a new entry to correct it.'); END;
CREATE TRIGGER keep_party_reminders BEFORE DELETE ON party_reminders BEGIN SELECT RAISE(ABORT, 'Saved records cannot be deleted.'); END;
