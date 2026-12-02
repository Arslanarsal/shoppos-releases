use crate::catalog::audit;
use crate::error::{user, Error, Result};
use crate::util::{check_date, now_iso};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, Debug, Default)]
pub struct PartyInput {
    #[serde(default)]
    pub id: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub cnic: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Deserialize, Debug)]
pub struct EntryInput {
    pub client_token: String,
    pub party_id: i64,
    pub business_date: String,
    pub kind: String,
    pub amount: i64,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub remind_days: Option<i64>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct PaymentInput {
    #[serde(default)]
    pub party_id: Option<i64>,
    #[serde(default)]
    pub party_name: String,
    #[serde(default)]
    pub phone: String,
    pub received: i64,
    #[serde(default)]
    pub remind_days: Option<i64>,
}

fn clean(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

pub fn remind_days_default(conn: &Connection) -> Result<i64> {
    Ok(crate::settings::get(conn, "reminder_days")?.as_i64().unwrap_or(30).clamp(1, 3650))
}

pub fn party_save(conn: &Connection, p: &PartyInput) -> Result<i64> {
    let name = clean(&p.name, 120);
    if name.is_empty() {
        return user("Please type the party name");
    }
    let now = now_iso();
    let (phone, cnic, address, notes) = (clean(&p.phone, 60), clean(&p.cnic, 60), clean(&p.address, 400), clean(&p.notes, 2000));
    match p.id {
        Some(id) => {
            let before = party_row(conn, id)?;
            conn.execute(
                "UPDATE parties SET name=?1, phone=?2, cnic=?3, address=?4, notes=?5, updated_at=?6 WHERE id=?7",
                params![name, phone, cnic, address, notes, now, id],
            )?;
            audit(conn, "party", Some(id), "update", &json!({ "from": before, "to": party_row(conn, id)? }))?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO parties(name,phone,cnic,address,notes,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
                params![name, phone, cnic, address, notes, now],
            )?;
            let id = conn.last_insert_rowid();
            audit(conn, "party", Some(id), "create", &json!({ "name": name }))?;
            Ok(id)
        }
    }
}

fn party_row(conn: &Connection, id: i64) -> Result<Value> {
    conn.query_row("SELECT id,name,phone,cnic,address,notes,created_at FROM parties WHERE id=?1", [id], |r| {
        Ok(json!({ "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "phone": r.get::<_, String>(2)?, "cnic": r.get::<_, String>(3)?,
            "address": r.get::<_, String>(4)?, "notes": r.get::<_, String>(5)?, "created_at": r.get::<_, String>(6)? }))
    })
    .optional()?
    .ok_or_else(|| Error::NotFound("Party not found".into()))
}

pub fn balance(conn: &Connection, id: i64) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(CASE kind WHEN 'gave' THEN amount ELSE -amount END),0) FROM party_entries WHERE party_id=?1",
        [id],
        |r| r.get(0),
    )?)
}

fn add_entry(conn: &Connection, token: &str, party_id: i64, date: &str, kind: &str, amount: i64, note: &str, txn_id: Option<i64>) -> Result<()> {
    if amount <= 0 {
        return user("The amount must be more than zero");
    }
    conn.execute(
        "INSERT INTO party_entries(party_id,business_date,kind,amount,note,txn_id,client_token,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![party_id, date, kind, amount, clean(note, 500), txn_id, token, now_iso()],
    )?;
    Ok(())
}

fn add_days(date: &str, days: i64) -> String {
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").map(|d| (d + chrono::Duration::days(days)).format("%Y-%m-%d").to_string()).unwrap_or_else(|_| date.to_string())
}

fn refresh_reminder(conn: &Connection, party_id: i64, date: &str, days: Option<i64>) -> Result<()> {
    let bal = balance(conn, party_id)?;
    let open: Option<i64> = conn.query_row("SELECT id FROM party_reminders WHERE party_id=?1 AND done_at IS NULL ORDER BY id DESC LIMIT 1", [party_id], |r| r.get(0)).optional()?;
    if bal == 0 {
        if let Some(id) = open {
            conn.execute("UPDATE party_reminders SET done_at=?1, note=note || ' (paid in full)' WHERE id=?2", params![now_iso(), id])?;
        }
        return Ok(());
    }
    let days = match days {
        Some(d) => d.clamp(1, 3650),
        None => remind_days_default(conn)?,
    };
    let due = add_days(date, days);
    match open {
        Some(id) => {
            conn.execute("UPDATE party_reminders SET due_date=?1 WHERE id=?2", params![due, id])?;
        }
        None => {
            conn.execute("INSERT INTO party_reminders(party_id,due_date,created_at) VALUES(?1,?2,?3)", params![party_id, due, now_iso()])?;
        }
    }
    Ok(())
}

pub fn entry_post(conn: &Connection, e: &EntryInput) -> Result<Value> {
    let exists: Option<i64> = conn.query_row("SELECT id FROM party_entries WHERE client_token=?1", [&e.client_token], |r| r.get(0)).optional()?;
    if exists.is_none() {
        if e.kind != "gave" && e.kind != "got" {
            return user("Choose Received or Gave");
        }
        party_row(conn, e.party_id)?;
        let date = check_date(&e.business_date)?;
        add_entry(conn, &e.client_token, e.party_id, &date, &e.kind, e.amount, &e.note, None)?;
        refresh_reminder(conn, e.party_id, &date, e.remind_days)?;
    }
    party_get(conn, e.party_id)
}

pub fn find_or_create(conn: &Connection, p: &PaymentInput, fallback_name: &str) -> Result<i64> {
    if let Some(id) = p.party_id {
        party_row(conn, id)?;
        return Ok(id);
    }
    let name = if p.party_name.trim().is_empty() { fallback_name.trim() } else { p.party_name.trim() };
    if name.is_empty() {
        return user("Type the customer name so the remaining amount can be added to their account");
    }
    let found: Option<i64> = conn.query_row("SELECT id FROM parties WHERE name=?1 COLLATE NOCASE ORDER BY id LIMIT 1", [name], |r| r.get(0)).optional()?;
    match found {
        Some(id) => Ok(id),
        None => party_save(conn, &PartyInput { name: name.into(), phone: p.phone.clone(), ..Default::default() }),
    }
}

pub fn record_sale(conn: &Connection, txn_id: i64, number: &str, date: &str, total: i64, customer: &str, p: &PaymentInput) -> Result<()> {
    if p.received < 0 {
        return user("The amount received cannot be less than zero");
    }
    if p.received > total {
        return user("The amount received is more than the total");
    }
    if p.received == total && p.party_id.is_none() && p.party_name.trim().is_empty() {
        return Ok(());
    }
    let party = find_or_create(conn, p, customer)?;
    add_entry(conn, &format!("sale-{txn_id}-gave"), party, date, "gave", total, &format!("Sale {number}"), Some(txn_id))?;
    if p.received > 0 {
        add_entry(conn, &format!("sale-{txn_id}-got"), party, date, "got", p.received, &format!("Paid at sale {number}"), Some(txn_id))?;
    }
    refresh_reminder(conn, party, date, p.remind_days)
}

pub fn sale_payment(conn: &Connection, txn_id: i64) -> Result<Option<Value>> {
    let rows: Vec<(i64, String, i64, String)> = conn
        .prepare("SELECT e.party_id, e.kind, e.amount, p.name FROM party_entries e JOIN parties p ON p.id=e.party_id WHERE e.txn_id=?1")?
        .query_map([txn_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<std::result::Result<_, _>>()?;
    if rows.is_empty() {
        return Ok(None);
    }
    let gave: i64 = rows.iter().filter(|r| r.1 == "gave").map(|r| r.2).sum();
    let got: i64 = rows.iter().filter(|r| r.1 == "got").map(|r| r.2).sum();
    Ok(Some(json!({ "party_id": rows[0].0, "party_name": rows[0].3, "received": got, "remaining": gave - got })))
}

fn reminder_of(conn: &Connection, party_id: i64) -> Result<Value> {
    Ok(conn
        .query_row("SELECT id, due_date, note FROM party_reminders WHERE party_id=?1 AND done_at IS NULL ORDER BY id DESC LIMIT 1", [party_id], |r| {
            Ok(json!({ "id": r.get::<_, i64>(0)?, "due_date": r.get::<_, String>(1)?, "note": r.get::<_, String>(2)? }))
        })
        .optional()?
        .unwrap_or(Value::Null))
}

pub fn party_get(conn: &Connection, id: i64) -> Result<Value> {
    let mut p = party_row(conn, id)?;
    let mut run = 0i64;
    let entries: Vec<Value> = conn
        .prepare(
            "SELECT e.id, e.business_date, e.kind, e.amount, e.note, e.txn_id, t.number, e.created_at FROM party_entries e LEFT JOIN txns t ON t.id=e.txn_id
             WHERE e.party_id=?1 ORDER BY e.business_date, e.id",
        )?
        .query_map([id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?, r.get::<_, Option<i64>>(5)?, r.get::<_, Option<String>>(6)?, r.get::<_, String>(7)?))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?
        .into_iter()
        .map(|(eid, d, k, a, n, tid, num, c)| {
            run += if k == "gave" { a } else { -a };
            json!({ "id": eid, "business_date": d, "kind": k, "amount": a, "note": n, "txn_id": tid, "txn_number": num, "created_at": c, "balance": run })
        })
        .collect();
    p["entries"] = Value::Array(entries);
    p["balance"] = json!(balance(conn, id)?);
    p["reminder"] = reminder_of(conn, id)?;
    Ok(p)
}

pub fn party_list(conn: &Connection, q: &str) -> Result<Value> {
    let like = format!("%{}%", q.trim());
    let rows: Vec<Value> = conn
        .prepare(
            "SELECT p.id, p.name, p.phone, p.cnic,
               COALESCE((SELECT SUM(CASE kind WHEN 'gave' THEN amount ELSE -amount END) FROM party_entries e WHERE e.party_id=p.id),0) AS bal,
               (SELECT MAX(business_date) FROM party_entries e WHERE e.party_id=p.id),
               (SELECT due_date FROM party_reminders r WHERE r.party_id=p.id AND r.done_at IS NULL ORDER BY r.id DESC LIMIT 1)
             FROM parties p WHERE ?1='%%' OR p.name LIKE ?1 OR p.phone LIKE ?1 OR p.cnic LIKE ?1 ORDER BY p.name COLLATE NOCASE",
        )?
        .query_map([&like], |r| {
            Ok(json!({ "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "phone": r.get::<_, String>(2)?, "cnic": r.get::<_, String>(3)?,
                "balance": r.get::<_, i64>(4)?, "last_date": r.get::<_, Option<String>>(5)?, "due_date": r.get::<_, Option<String>>(6)? }))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let get: i64 = rows.iter().map(|r| r["balance"].as_i64().unwrap_or(0)).filter(|b| *b > 0).sum();
    let give: i64 = rows.iter().map(|r| r["balance"].as_i64().unwrap_or(0)).filter(|b| *b < 0).map(|b| -b).sum();
    Ok(json!({ "rows": rows, "will_get": get, "will_give": give }))
}

pub fn reminder_set(conn: &Connection, party_id: i64, due: &str) -> Result<Value> {
    let due = check_date(due)?;
    party_row(conn, party_id)?;
    let open: Option<i64> = conn.query_row("SELECT id FROM party_reminders WHERE party_id=?1 AND done_at IS NULL ORDER BY id DESC LIMIT 1", [party_id], |r| r.get(0)).optional()?;
    match open {
        Some(id) => conn.execute("UPDATE party_reminders SET due_date=?1 WHERE id=?2", params![due, id])?,
        None => conn.execute("INSERT INTO party_reminders(party_id,due_date,created_at) VALUES(?1,?2,?3)", params![party_id, due, now_iso()])?,
    };
    party_get(conn, party_id)
}

pub fn reminder_done(conn: &Connection, party_id: i64) -> Result<Value> {
    conn.execute("UPDATE party_reminders SET done_at=?1 WHERE party_id=?2 AND done_at IS NULL", params![now_iso(), party_id])?;
    party_get(conn, party_id)
}

pub fn reminders_due(conn: &Connection, today: &str) -> Result<Value> {
    let rows: Vec<Value> = conn
        .prepare(
            "SELECT r.party_id, p.name, p.phone, r.due_date,
               COALESCE((SELECT SUM(CASE kind WHEN 'gave' THEN amount ELSE -amount END) FROM party_entries e WHERE e.party_id=p.id),0)
             FROM party_reminders r JOIN parties p ON p.id=r.party_id WHERE r.done_at IS NULL AND r.due_date <= ?1 ORDER BY r.due_date",
        )?
        .query_map([today], |r| {
            Ok(json!({ "party_id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "phone": r.get::<_, String>(2)?, "due_date": r.get::<_, String>(3)?, "balance": r.get::<_, i64>(4)? }))
        })?
        .collect::<std::result::Result<_, _>>()?;
    Ok(Value::Array(rows))
}
