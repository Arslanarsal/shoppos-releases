use base64::Engine;
use pos_core::db::{Migration, MIGRATIONS};
use pos_core::Core;
use serde_json::{json, Value};
use std::path::Path;

const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
    0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn jpeg(tag: u8) -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, tag];
    v.extend(std::iter::repeat_n(tag, 5000));
    v.extend([0xFF, 0xD9]);
    v
}

fn ok(core: &Core, cmd: &str, args: Value) -> Value {
    let r = core.call(cmd, args.clone());
    assert_eq!(r["ok"], true, "{cmd} {args} failed: {}", r["error"]);
    r["data"].clone()
}

fn err(core: &Core, cmd: &str, args: Value) -> String {
    let r = core.call(cmd, args);
    assert_eq!(r["ok"], false, "{cmd} should have failed but returned {}", r["data"]);
    r["error"]["message"].as_str().unwrap_or("").to_string()
}

fn tok() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn new_shop(dir: &Path) -> Core {
    let core = Core::new(dir, "1.0.0-test");
    assert_eq!(core.open()["state"], "new");
    let st = ok(&core, "shop_create", json!({ "shop_name": "Arslan Furniture and Bikes", "currency_symbol": "Rs", "money_decimals": 0 }));
    assert_eq!(st["state"], "ready");
    core
}

fn b64(b: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(b)
}

#[test]
fn a_custom_fields_photo_and_filter() {
    let t = tempfile::tempdir().unwrap();
    let core = new_shop(&t.path().join("data"));

    let logo = ok(&core, "logo_store", json!({ "name": "logo.png", "data": b64(PNG) }));
    let logo_file = logo["shop_logo"].as_str().unwrap().to_string();
    assert!(t.path().join("data").join(&logo_file).exists());

    let furniture = ok(&core, "category_create", json!({ "name": "Furniture" }))["id"].as_i64().unwrap();
    let scooter_cat = ok(&core, "category_create", json!({ "name": "Scooter" }))["id"].as_i64().unwrap();
    assert!(err(&core, "category_create", json!({ "name": "furniture" })).contains("already exists"));

    let downloads = t.path().join("Downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let original = downloads.join("desk.jpg");
    std::fs::write(&original, jpeg(7)).unwrap();
    let bytes = std::fs::read(&original).unwrap();
    let photo = ok(&core, "photo_store", json!({ "name": "desk.jpg", "data": b64(&bytes) }));

    let material = ok(&core, "field_create", json!({ "category_id": furniture, "name": "Material", "kind": "choice", "options": ["Wood", "Metal"] }));
    let drawers = ok(&core, "field_create", json!({ "category_id": furniture, "name": "Drawer count", "kind": "int", "group_name": "Size", "show_in_list": true, "show_on_receipt": true }));
    let length = ok(&core, "field_create", json!({ "category_id": furniture, "name": "Length", "kind": "decimal", "unit": "cm", "group_name": "Size" }));

    let desk = ok(&core, "item_save", json!({
        "category_id": furniture, "name": "Office desk", "tracking": "quantity",
        "values": { drawers["id"].to_string(): 4, material["id"].to_string(): "wood", length["id"].to_string(): "120.50", "new:a": "Scratch on left leg" },
        "new_fields": [{ "key": "a", "name": "Condition note", "kind": "longtext" }],
        "add_photos": [photo]
    }));
    let desk_id = desk["item"]["id"].as_i64().unwrap();
    assert_eq!(desk["values"][drawers["id"].to_string()], 4);
    assert_eq!(desk["values"][material["id"].to_string()], "Wood");
    assert_eq!(desk["values"][length["id"].to_string()], "120.5");
    let only_item = desk["fields"].as_array().unwrap().iter().find(|f| f["name"] == "Condition note").unwrap();
    assert_eq!(only_item["item_id"], desk_id);

    ok(&core, "item_save", json!({ "category_id": furniture, "name": "Small desk", "values": { drawers["id"].to_string(): 2 } }));
    ok(&core, "item_save", json!({ "category_id": scooter_cat, "name": "Honda", "tracking": "unique", "identifier": "CH-1" }));

    let found = ok(&core, "item_search", json!({ "category_id": furniture, "status": "all", "filters": [{ "field_id": drawers["id"], "op": "eq", "value": "4" }] }));
    assert_eq!(found["total"], 1);
    assert_eq!(found["rows"][0]["id"], desk_id);
    assert_eq!(found["rows"][0]["fields"][drawers["id"].to_string()], "4");
    let gt = ok(&core, "item_search", json!({ "status": "all", "filters": [{ "field_id": length["id"], "op": "between", "value": "100", "value2": "130" }] }));
    assert_eq!(gt["total"], 1);

    std::fs::rename(&original, t.path().join("moved.jpg")).unwrap();
    std::fs::remove_file(t.path().join("moved.jpg")).unwrap();
    let again = ok(&core, "item_get", json!({ "id": desk_id }));
    let f = again["photos"][0]["file"].as_str().unwrap();
    let kept = t.path().join("data").join(f);
    assert!(kept.exists(), "photo copy must survive the original being deleted");
    assert_eq!(std::fs::read(kept).unwrap(), bytes);

    ok(&core, "settings_set", json!({ "shop_name": "Arslan Store" }));
    ok(&core, "item_save", json!({ "id": desk_id, "category_id": furniture, "name": "Office desk XL", "values": { drawers["id"].to_string(): 5 } }));
    let h = ok(&core, "item_history", json!({ "id": desk_id }));
    assert!(h["edits"].as_array().unwrap().len() >= 2);

    let req = ok(&core, "field_create", json!({ "category_id": furniture, "name": "Colour", "kind": "text", "required": true }));
    assert!(err(&core, "item_save", json!({ "category_id": furniture, "name": "No colour" })).contains("Colour"));
    ok(&core, "field_archive", json!({ "id": req["id"], "archived": true }));
    ok(&core, "item_save", json!({ "category_id": furniture, "name": "Now fine" }));
}

#[test]
fn a_thousand_fields() {
    let t = tempfile::tempdir().unwrap();
    let core = new_shop(t.path());
    let cat = ok(&core, "category_create", json!({ "name": "Big" }))["id"].as_i64().unwrap();
    let defs: Vec<Value> = (0..1000)
        .map(|i| json!({ "category_id": cat, "name": format!("Field {i:04}"), "kind": if i % 2 == 0 { "int" } else { "text" }, "group_name": format!("Group {}", i / 50) }))
        .collect();
    let start = std::time::Instant::now();
    ok(&core, "field_create_many", json!({ "fields": defs }));
    let list = ok(&core, "field_list", json!({ "category_id": cat }));
    assert_eq!(list.as_array().unwrap().len(), 1000);
    let mut values = serde_json::Map::new();
    for f in list.as_array().unwrap().iter().take(1000) {
        let v = if f["kind"] == "int" { json!(f["id"].as_i64().unwrap() % 7) } else { json!(format!("text {}", f["id"])) };
        values.insert(f["id"].to_string(), v);
    }
    let item = ok(&core, "item_save", json!({ "category_id": cat, "name": "Thing", "values": values }));
    assert_eq!(item["values"].as_object().unwrap().len(), 1000);
    let target = &list[998];
    let res = ok(&core, "item_search", json!({ "filters": [{ "field_id": target["id"], "op": "eq", "value": target["id"].as_i64().unwrap() % 7 }] }));
    assert_eq!(res["total"], 1);
    assert!(start.elapsed().as_secs() < 30, "1000 fields took {:?}", start.elapsed());
}

fn setup_desks(core: &Core) -> (i64, i64) {
    let cat = ok(core, "category_create", json!({ "name": "Furniture" }))["id"].as_i64().unwrap();
    let desk = ok(core, "item_save", json!({ "category_id": cat, "name": "Desk" }))["item"]["id"].as_i64().unwrap();
    (cat, desk)
}

#[test]
fn b_desks_profit() {
    let t = tempfile::tempdir().unwrap();
    let core = new_shop(t.path());
    let (_, desk) = setup_desks(&core);
    let token = tok();
    let p = ok(&core, "purchase_post", json!({ "client_token": token, "business_date": "2026-03-10", "party": "Ali Traders", "lines": [{ "item_id": desk, "qty": 10, "unit_price": 800000 }] }));
    let again = ok(&core, "purchase_post", json!({ "client_token": token, "business_date": "2026-03-10", "lines": [{ "item_id": desk, "qty": 10, "unit_price": 800000 }] }));
    assert_eq!(again["duplicate"], true);
    assert_eq!(again["id"], p["id"]);
    let s = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-04-05", "party": "Bilal", "lines": [{ "item_id": desk, "qty": 3, "unit_price": 1200000 }] }));
    assert_eq!(s["total"], 3_600_000);

    let march = ok(&core, "report_figures", json!({ "from": "2026-03-01", "to": "2026-03-31" }));
    assert_eq!(march["purchase_spend"], 8_000_000);
    assert_eq!(march["qty_purchased"], 10);
    let april = ok(&core, "report_figures", json!({ "from": "2026-04-01", "to": "2026-04-30" }));
    assert_eq!(april["sales_revenue"], 3_600_000);
    assert_eq!(april["cogs"], 2_400_000);
    assert_eq!(april["gross_profit"], 1_200_000);
    assert_eq!(april["refunds"], 0);
    assert_eq!(april["net_sales"], 3_600_000);
    assert_eq!(april["stock_qty"], 7);
    assert_eq!(ok(&core, "item_get", json!({ "id": desk }))["stock"]["qty"], 7);
    assert_eq!(ok(&core, "item_stock_on", json!({ "id": desk, "date": "2026-03-31" }))["qty"], 10);
    assert_eq!(ok(&core, "item_stock_on", json!({ "id": desk, "date": "2026-03-01" }))["qty"], 0);

    let drill_p = ok(&core, "line_search", json!({ "kinds": ["purchase", "reversal:purchase"], "from": "2026-03-01", "to": "2026-03-31" }));
    assert_eq!(drill_p["total"], 1);
    assert_eq!(drill_p["sum_net"], 8_000_000);
    assert_eq!(drill_p["rows"][0]["unit_price"], 800000);
    let drill_s = ok(&core, "line_search", json!({ "kinds": ["sale"], "from": "2026-04-01", "to": "2026-04-30" }));
    assert_eq!(drill_s["sum_net"], 3_600_000);
    assert_eq!(drill_s["sum_cost"], 2_400_000);

    let on15 = ok(&core, "line_search", json!({ "kinds": ["purchase"], "from": "2026-03-10", "to": "2026-03-10" }));
    assert_eq!(on15["rows"][0]["qty"], 10);

    let m = ok(&core, "report_monthly", json!({ "from": "2026-03-01", "to": "2026-04-30" }));
    assert_eq!(m["months"].as_array().unwrap().len(), 2);
    assert_eq!(m["total"]["gross_profit"], 1_200_000);
    let csv = ok(&core, "export_csv", json!({ "kind": "monthly", "params": { "from": "2026-03-01", "to": "2026-04-30" } }));
    assert!(csv["csv"].as_str().unwrap().contains("2026-04"));
    assert!(csv["csv"].as_str().unwrap().contains("12000.00"));

    let msg = err(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-04-06", "lines": [{ "item_id": desk, "qty": 8, "unit_price": 1 }] }));
    assert!(msg.contains("Only 7"), "{msg}");
    let msg = err(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "lines": [{ "item_id": desk, "qty": 1, "unit_price": 1 }] }));
    assert!(msg.contains("Only 0"), "{msg}");
}

#[test]
fn b_fifo_batches_discounts_and_returns() {
    let t = tempfile::tempdir().unwrap();
    let core = new_shop(t.path());
    let (_, chair) = setup_desks(&core);
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-01-01", "lines": [{ "item_id": chair, "qty": 5, "unit_price": 100000 }] }));
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-02-01", "lines": [{ "item_id": chair, "qty": 5, "unit_price": 133333 }] }));
    let s = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "discount": 100,
        "lines": [{ "item_id": chair, "qty": 4, "unit_price": 200000 }, { "item_id": chair, "qty": 3, "unit_price": 200000, "line_discount": 50 }] }));
    assert_eq!(s["total"], 1_400_000 - 150);
    let l1 = &s["lines"][0];
    let l2 = &s["lines"][1];
    assert_eq!(l1["cost"], 400000);
    assert_eq!(l2["cost"], 100000 + 266666);
    assert_eq!(l1["net"].as_i64().unwrap() + l2["net"].as_i64().unwrap(), 1_399_850);

    let r = ok(&core, "return_post", json!({ "client_token": tok(), "sale_id": s["id"], "business_date": "2026-03-02", "reason": "Broken leg", "lines": [{ "line_id": l2["id"], "qty": 1 }] }));
    assert_eq!(r["lines"][0]["cost"], 133333);
    let f = ok(&core, "report_figures", json!({ "from": "2026-03-01", "to": "2026-03-31" }));
    assert_eq!(f["refunds"], r["total"]);
    assert_eq!(f["cogs"], 400000 + 266666 + 100000 - 133333);
    assert_eq!(f["stock_qty"], 4);
    assert!(err(&core, "return_post", json!({ "client_token": tok(), "sale_id": s["id"], "business_date": "2026-03-02", "reason": "x", "lines": [{ "line_id": l2["id"], "qty": 3 }] })).contains("Only 2"));
    let r2 = ok(&core, "return_post", json!({ "client_token": tok(), "sale_id": s["id"], "business_date": "2026-03-03", "reason": "Rest", "lines": [{ "line_id": l2["id"], "qty": 2 }] }));
    assert_eq!(r2["total"].as_i64().unwrap() + r["total"].as_i64().unwrap(), l2["net"].as_i64().unwrap());
    let all = ok(&core, "report_figures", json!({ "from": "2026-01-01", "to": "2026-12-31" }));
    assert_eq!(all["stock_qty"], 6);
    assert_eq!(all["stock_value"], 766665);
}

#[test]
fn c_unique_scooter_reversal() {
    let t = tempfile::tempdir().unwrap();
    let core = new_shop(t.path());
    let cat = ok(&core, "category_create", json!({ "name": "Scooter" }))["id"].as_i64().unwrap();
    let chassis = ok(&core, "field_create", json!({ "category_id": cat, "name": "Model year", "kind": "int" }));
    let sc = ok(&core, "item_save", json!({ "category_id": cat, "name": "Used Vespa", "tracking": "unique", "identifier": "CHS-778899", "values": { chassis["id"].to_string(): 2019 } }));
    let id = sc["item"]["id"].as_i64().unwrap();
    assert!(err(&core, "item_save", json!({ "category_id": cat, "name": "Copy", "tracking": "unique", "identifier": "chs-778899" })).contains("already used"));
    assert!(err(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-05-01", "lines": [{ "item_id": id, "qty": 2, "unit_price": 1 }] })).contains("quantity 1"));
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-05-01", "lines": [{ "item_id": id, "qty": 1, "unit_price": 15000000 }] }));
    let sale = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-05-10", "party": "Usman", "lines": [{ "item_id": id, "qty": 1, "unit_price": 18000000 }] }));
    let msg = err(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-05-11", "lines": [{ "item_id": id, "qty": 1, "unit_price": 18000000 }] }));
    assert!(msg.contains("not in stock"), "{msg}");
    assert!(err(&core, "reverse_post", json!({ "client_token": tok(), "txn_id": sale["id"], "business_date": "2026-05-12", "reason": "" })).contains("reason"));
    let rev = ok(&core, "reverse_post", json!({ "client_token": tok(), "txn_id": sale["id"], "business_date": "2026-05-12", "reason": "Customer cancelled, money returned" }));
    assert_eq!(rev["related"]["number"], sale["number"]);
    assert!(err(&core, "reverse_post", json!({ "client_token": tok(), "txn_id": sale["id"], "business_date": "2026-05-12", "reason": "again" })).contains("already reversed"));
    let orig = ok(&core, "txn_get", json!({ "id": sale["id"] }));
    assert_eq!(orig["reversed_by"]["number"], rev["number"]);
    let hist = ok(&core, "line_search", json!({ "item_id": id }));
    assert_eq!(hist["total"], 3);
    assert_eq!(ok(&core, "item_get", json!({ "id": id }))["stock"]["qty"], 1);
    let f = ok(&core, "report_figures", json!({ "from": "2026-05-01", "to": "2026-05-31" }));
    assert_eq!(f["sales_revenue"], 18000000);
    assert_eq!(f["refunds"], 18000000);
    assert_eq!(f["gross_profit"], 0);
    ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-05-20", "lines": [{ "item_id": id, "qty": 1, "unit_price": 17500000 }] }));
    assert_eq!(ok(&core, "item_get", json!({ "id": id }))["stock"]["qty"], 0);
}

#[test]
fn records_cannot_be_deleted_or_edited() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().to_path_buf();
    let core = new_shop(&dir);
    let (_, desk) = setup_desks(&core);
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-01-01", "lines": [{ "item_id": desk, "qty": 1, "unit_price": 5 }] }));
    core.close();
    let c = rusqlite::Connection::open(dir.join("shop.db")).unwrap();
    for sql in ["DELETE FROM txns", "DELETE FROM items", "UPDATE txn_lines SET net=0", "DELETE FROM stock_moves", "DELETE FROM audit_log", "DELETE FROM categories"] {
        let e = c.execute(sql, []).unwrap_err().to_string();
        assert!(e.contains("cannot be"), "{sql}: {e}");
    }
}

#[test]
fn d_backup_and_restore_on_new_computer() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("pc1");
    let drive = t.path().join("E_drive");
    std::fs::create_dir_all(&drive).unwrap();
    let core = new_shop(&a);
    ok(&core, "logo_store", json!({ "name": "logo.png", "data": b64(PNG) }));
    ok(&core, "settings_set", json!({ "receipt_footer": "No refunds after 7 days", "accent": "#aa3300", "backup_dest": "" }));
    let (cat, desk) = setup_desks(&core);
    let f = ok(&core, "field_create", json!({ "category_id": cat, "name": "Drawers", "kind": "int", "show_on_receipt": true }));
    let photo = ok(&core, "photo_store", json!({ "name": "d.jpg", "data": b64(&jpeg(9)) }));
    ok(&core, "item_save", json!({ "id": desk, "category_id": cat, "name": "Desk", "values": { f["id"].to_string(): 4 }, "add_photos": [photo] }));
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "lines": [{ "item_id": desk, "qty": 10, "unit_price": 800000 }] }));
    let sale = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-04-01", "lines": [{ "item_id": desk, "qty": 3, "unit_price": 1200000 }] }));

    let st = ok(&core, "backup_now", json!({}));
    assert!(st["path"].as_str().unwrap().contains("local-backups"));

    let missing = t.path().join("unplugged");
    ok(&core, "settings_set", json!({ "backup_dest": missing.display().to_string() }));
    let msg = err(&core, "backup_now", json!({}));
    assert!(msg.contains("plug it in"), "{msg}");
    let bs = ok(&core, "backup_status", json!({}));
    assert_eq!(bs["dest_available"], false);
    assert!(bs["last_error"].as_str().unwrap().contains("cannot be found"));

    ok(&core, "settings_set", json!({ "backup_dest": drive.display().to_string() }));
    let res = ok(&core, "backup_now", json!({ "deep": true }));
    let snap = res["path"].as_str().unwrap().to_string();
    assert_eq!(res["files"], 2);
    let bs = ok(&core, "backup_status", json!({}));
    assert!(bs["last_success_at"].is_string());
    assert_eq!(bs["last_error"], Value::Null);
    ok(&core, "backup_now", json!({}));

    let original_receipt = ok(&core, "txn_get", json!({ "id": sale["id"] }));
    let original_item = ok(&core, "item_get", json!({ "id": desk }));
    let original_settings = ok(&core, "settings_get", json!({}));
    drop(core);

    let b = t.path().join("pc2");
    let fresh = Core::new(&b, "1.0.0-test");
    assert_eq!(fresh.open()["state"], "new");
    let found = ok(&fresh, "restore_find", json!({ "path": drive.display().to_string() }));
    assert_eq!(found.as_array().unwrap().len(), 2);
    ok(&fresh, "restore_verify", json!({ "path": snap }));
    let r = ok(&fresh, "restore_apply", json!({ "path": snap }));
    assert_eq!(r["status"]["state"], "ready");
    assert_eq!(ok(&fresh, "txn_get", json!({ "id": sale["id"] })), original_receipt);
    let item = ok(&fresh, "item_get", json!({ "id": desk }));
    assert_eq!(item["values"], original_item["values"]);
    assert_eq!(item["stock"]["qty"], 7);
    let pf = item["photos"][0]["file"].as_str().unwrap();
    assert!(b.join(pf).exists());
    let s2 = ok(&fresh, "settings_get", json!({}));
    assert_eq!(s2["receipt_footer"], original_settings["receipt_footer"]);
    assert_eq!(s2["shop_logo"], original_settings["shop_logo"]);
    assert!(b.join(s2["shop_logo"].as_str().unwrap()).exists());
    assert_eq!(original_receipt["lines"][0]["details"][0]["value"], "4");

    let photo_in_backup = Path::new(&snap).parent().unwrap().parent().unwrap().join("files").join(pf);
    std::fs::write(&photo_in_backup, b"corrupt").unwrap();
    assert!(err(&fresh, "restore_verify", json!({ "path": snap })).contains("damaged"));
}

#[test]
fn d_missing_database_is_never_replaced_with_empty() {
    let t = tempfile::tempdir().unwrap();
    let core = new_shop(t.path());
    setup_desks(&core);
    drop(core);
    std::fs::rename(t.path().join("shop.db"), t.path().join("lost.db")).unwrap();
    let _ = std::fs::remove_file(t.path().join("shop.db-wal"));
    let core = Core::new(t.path(), "1.0.0-test");
    assert_eq!(core.open()["state"], "missing_data");
    assert!(!t.path().join("shop.db").exists());
    assert!(err(&core, "shop_create", json!({ "shop_name": "x" })).contains("already exists"));
}

fn v1_only() -> Vec<Migration> {
    MIGRATIONS.iter().filter(|m| m.version == 1).copied().collect()
}

#[test]
fn e_upgrade_v1_to_v2_keeps_data() {
    let t = tempfile::tempdir().unwrap();
    let v1 = Core::with_migrations(t.path(), "0.1.0", v1_only());
    v1.open();
    ok(&v1, "shop_create", json!({ "shop_name": "Old Shop" }));
    let cat = ok(&v1, "category_create", json!({ "name": "Chairs" }))["id"].as_i64().unwrap();
    v1.close();
    {
        let c = rusqlite::Connection::open(t.path().join("shop.db")).unwrap();
        assert_eq!(pos_core::db::schema_version(&c).unwrap(), 1);
        c.execute("INSERT INTO items(category_id,name,tracking,created_at,updated_at) VALUES(?1,'Old chair','quantity','x','x')", [cat]).unwrap();
    }
    drop(v1);
    let v2 = Core::new(t.path(), "0.2.0");
    let st = v2.open();
    assert_eq!(st["state"], "ready", "{st}");
    assert_eq!(st["migrated_from"], 1);
    assert_eq!(st["schema_version"], pos_core::db::latest_version());
    let safety = st["safety_copy"].as_str().unwrap();
    let sc = rusqlite::Connection::open(safety).unwrap();
    assert_eq!(pos_core::db::schema_version(&sc).unwrap(), 1);
    let res = ok(&v2, "item_search", json!({ "text": "Old chair" }));
    assert_eq!(res["total"], 1);
    let id = res["rows"][0]["id"].as_i64().unwrap();
    ok(&v2, "item_save", json!({ "id": id, "category_id": cat, "name": "Old chair", "reorder_level": 3 }));
    let low = ok(&v2, "item_search", json!({ "status": "low" }));
    assert_eq!(low["total"], 1);
}

#[test]
fn e_failed_migration_keeps_data_and_recovers() {
    let t = tempfile::tempdir().unwrap();
    let core = new_shop(t.path());
    let (_, desk) = setup_desks(&core);
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-01-01", "lines": [{ "item_id": desk, "qty": 2, "unit_price": 5 }] }));
    drop(core);

    let mut bad: Vec<Migration> = MIGRATIONS.to_vec();
    bad.push(Migration { version: 99, name: "broken", sql: "CREATE TABLE half_done(x); INSERT INTO nope VALUES(1);" });
    let broken = Core::with_migrations(t.path(), "9.9.9", bad);
    let st = broken.open();
    assert_eq!(st["state"], "migration_failed", "{st}");
    assert_eq!(st["schema_version"], pos_core::db::latest_version());
    assert!(st["message"].as_str().unwrap().contains("left exactly as it was"));
    assert!(Path::new(st["safety_copy"].as_str().unwrap()).exists());
    assert!(!broken.is_open());
    assert!(err(&broken, "item_search", json!({})).contains("not open"));
    let rec = ok(&broken, "recovery_list", json!({}));
    assert_eq!(rec.as_array().unwrap().len(), 1);
    drop(broken);
    {
        let c = rusqlite::Connection::open(t.path().join("shop.db")).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name='half_done'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "half applied migration must roll back");
    }
    let good = Core::new(t.path(), "1.0.1");
    assert_eq!(good.open()["state"], "ready");
    assert_eq!(ok(&good, "item_get", json!({ "id": desk }))["stock"]["qty"], 2);
    let path = rec[0]["path"].as_str().unwrap();
    let r = ok(&good, "recovery_restore", json!({ "path": path }));
    assert_eq!(r["status"]["state"], "ready");
    assert_eq!(ok(&good, "item_get", json!({ "id": desk }))["stock"]["qty"], 2);
}

#[test]
fn e_old_app_refuses_newer_data() {
    let t = tempfile::tempdir().unwrap();
    let core = new_shop(t.path());
    setup_desks(&core);
    drop(core);
    let before = std::fs::read(t.path().join("shop.db")).unwrap();
    let old = Core::with_migrations(t.path(), "0.1.0", v1_only());
    let st = old.open();
    assert_eq!(st["state"], "incompatible", "{st}");
    assert!(!old.is_open());
    drop(old);
    assert_eq!(std::fs::read(t.path().join("shop.db")).unwrap(), before);
}

#[test]
fn photos_reject_non_images() {
    let t = tempfile::tempdir().unwrap();
    let core = new_shop(t.path());
    assert!(err(&core, "photo_store", json!({ "name": "x.exe", "data": b64(b"MZ\x90\x00") })).contains("not a picture"));
}

#[test]
fn month_end_profit_loss_status_and_export() {
    let t = tempfile::tempdir().unwrap();
    let core = new_shop(&t.path().join("data"));
    let cat = ok(&core, "category_create", json!({ "name": "Bikes" }))["id"].as_i64().unwrap();
    let good = ok(&core, "item_save", json!({ "category_id": cat, "name": "Road bike", "tracking": "unique", "identifier": "RB1" }))["item"]["id"].as_i64().unwrap();
    let bad = ok(&core, "item_save", json!({ "category_id": cat, "name": "Old bike", "tracking": "unique", "identifier": "OB1" }))["item"]["id"].as_i64().unwrap();
    let helmets = ok(&core, "item_save", json!({ "category_id": cat, "name": "Helmet" }))["item"]["id"].as_i64().unwrap();
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-06-01", "lines": [
        { "item_id": good, "qty": 1, "unit_price": 5000000 }, { "item_id": bad, "qty": 1, "unit_price": 4000000 }, { "item_id": helmets, "qty": 10, "unit_price": 100000 }] }));
    ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-06-10", "lines": [{ "item_id": good, "qty": 1, "unit_price": 7000000 }] }));
    ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-06-12", "lines": [{ "item_id": bad, "qty": 1, "unit_price": 3000000 }] }));
    ok(&core, "adjust_post", json!({ "client_token": tok(), "business_date": "2026-06-20", "item_id": helmets, "delta": -2, "reason": "Damaged in storage" }));

    let m = ok(&core, "report_month_end", json!({ "from": "2026-06-01", "to": "2026-06-30" }));
    assert_eq!(m["total_profit"], 2000000);
    assert_eq!(m["total_loss"], 1000000 + 200000);
    assert_eq!(m["net_result"], 800000);
    assert_eq!(m["sold"]["qty"], 2);
    assert_eq!(m["unsold"]["qty"], 8);
    assert_eq!(m["unsold"]["value"], 800000);
    let losses: Vec<&str> = m["loss_items"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(losses, vec!["Old bike", "Helmet"]);
    assert_eq!(m["write_offs"][0]["reason"], "Damaged in storage");

    let it = ok(&core, "item_get", json!({ "id": bad }));
    assert_eq!(it["money"]["status"], "sold");
    assert_eq!(it["money"]["profit"], -1000000);
    assert_eq!(it["money"]["first_bought"], "2026-06-01");
    assert_eq!(it["money"]["last_sold"], "2026-06-12");
    assert_eq!(it["money"]["last_sale_price"], 3000000);

    ok(&core, "item_set_condition", json!({ "id": helmets, "condition": "damaged" }));
    let dmg = ok(&core, "item_search", json!({ "status": "damaged" }));
    assert_eq!(dmg["total"], 1);
    assert_eq!(dmg["rows"][0]["status"], "damaged");
    let sold = ok(&core, "item_search", json!({ "status": "sold" }));
    assert_eq!(sold["total"], 2);
    ok(&core, "item_archive", json!({ "id": good, "archived": true }));
    let all = ok(&core, "item_search", json!({ "status": "all" }));
    assert_eq!(all["total"], 3);
    let st: Vec<&str> = all["rows"].as_array().unwrap().iter().map(|r| r["status"].as_str().unwrap()).collect();
    assert_eq!(st, vec!["damaged", "sold", "inactive"]);

    let usb = t.path().join("usb");
    std::fs::create_dir_all(&usb).unwrap();
    let before = ok(&core, "backup_status", json!({}));
    let ex = ok(&core, "export_full", json!({ "path": usb.display().to_string() }));
    assert!(ex["path"].as_str().unwrap().contains("ShopPOS Backups"));
    assert_eq!(ok(&core, "backup_status", json!({}))["last_success_at"], before["last_success_at"]);
    let found = ok(&core, "restore_find", json!({ "path": usb.display().to_string() }));
    assert_eq!(found.as_array().unwrap().len(), 1);
    assert!(t.path().join("data").join("shop.db").exists(), "export copies, never moves");
}

#[test]
fn backup_runs_beside_sales_and_keeps_a_local_copy() {
    let dir = tempfile::tempdir().unwrap();
    let usb = dir.path().join("usb");
    std::fs::create_dir_all(&usb).unwrap();
    let core = std::sync::Arc::new(new_shop(&dir.path().join("shop")));
    let (_, desk) = setup_desks(&core);
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "lines": [{ "item_id": desk, "qty": 500, "unit_price": 100 }] }));
    ok(&core, "settings_set", json!({ "backup_dest": usb.display().to_string() }));
    let bg = {
        let c = core.clone();
        std::thread::spawn(move || {
            for _ in 0..5 {
                let r = c.call("backup_now", json!({ "deep": true }));
                assert_eq!(r["ok"], true, "backup failed while selling: {}", r["error"]);
            }
        })
    };
    for _ in 0..40 {
        ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-03-02", "lines": [{ "item_id": desk, "qty": 1, "unit_price": 200 }] }));
    }
    bg.join().unwrap();
    ok(&core, "backup_now", json!({ "deep": false }));
    let local = dir.path().join("shop").join("local-backups");
    let found = ok(&core, "restore_find", json!({ "path": local.display().to_string() }));
    assert!(found.as_array().map(|a| !a.is_empty()).unwrap_or(false), "a local copy is kept even when a USB drive is chosen");
    let on_usb = ok(&core, "restore_find", json!({ "path": usb.display().to_string() }));
    assert!(on_usb.as_array().map(|a| !a.is_empty()).unwrap_or(false));
}

#[test]
fn sale_photos_are_kept_and_cannot_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let core = new_shop(dir.path());
    let (_, desk) = setup_desks(&core);
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "lines": [{ "item_id": desk, "qty": 2, "unit_price": 100 }] }));
    let mut pics = vec![];
    for t in 1..=4u8 {
        pics.push(ok(&core, "photo_store", json!({ "name": format!("p{t}.jpg"), "data": b64(&jpeg(t)) })));
    }
    let s = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-03-02", "party": "Bilal", "photos": pics, "lines": [{ "item_id": desk, "qty": 1, "unit_price": 200 }] }));
    assert_eq!(s["photos"].as_array().unwrap().len(), 4);
    let bad = err(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-03-02", "photos": [{ "file": "../shop.db", "sha256": "x", "bytes": 1 }], "lines": [{ "item_id": desk, "qty": 1, "unit_price": 200 }] }));
    assert!(bad.contains("picture"));
    let db = rusqlite::Connection::open(dir.path().join("shop.db")).unwrap();
    assert!(db.execute("DELETE FROM txn_photos", []).is_err());
    assert!(db.execute("UPDATE txn_photos SET file='x'", []).is_err());
    let n: i64 = db.query_row("SELECT COUNT(*) FROM txn_lines WHERE txn_id=?1", [s["id"].as_i64().unwrap() + 1], |r| r.get(0)).unwrap();
    assert_eq!(n, 0, "a refused sale leaves nothing behind");
}

#[test]
fn correct_stock_reason_is_optional() {
    let dir = tempfile::tempdir().unwrap();
    let core = new_shop(dir.path());
    let (_, desk) = setup_desks(&core);
    let a = ok(&core, "adjust_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "item_id": desk, "delta": 3, "unit_cost": 100, "reason": "" }));
    assert_eq!(a["reason"], "Stock correction");
    let b = ok(&core, "adjust_post", json!({ "client_token": tok(), "business_date": "2026-03-02", "item_id": desk, "delta": -1, "reason": "Lost" }));
    assert_eq!(b["reason"], "Lost");
    let s = ok(&core, "item_search", json!({ "text": "Desk" }));
    assert_eq!(s["rows"][0]["stock"], 2);
}

#[test]
fn after_a_sale_photos_notes_and_customer_can_be_added_but_money_stays() {
    let dir = tempfile::tempdir().unwrap();
    let core = new_shop(dir.path());
    let (_, desk) = setup_desks(&core);
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "lines": [{ "item_id": desk, "qty": 3, "unit_price": 100 }, { "item_id": desk, "qty": 1, "unit_price": 160 }] }));
    let pv = ok(&core, "sale_cost_preview", json!({ "item_id": desk, "qty": 4, "date": "2026-03-02" }));
    assert_eq!(pv["cost"], 460, "cost of the next pieces, oldest first");
    let pv = ok(&core, "sale_cost_preview", json!({ "item_id": desk, "qty": 9, "date": "2026-03-02" }));
    assert!(pv["cost"].is_null());
    let s = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-03-02", "party": "Bilal", "lines": [{ "item_id": desk, "qty": 2, "unit_price": 200 }] }));
    let id = s["id"].as_i64().unwrap();
    let p1 = ok(&core, "photo_store", json!({ "name": "a.jpg", "data": b64(&jpeg(1)) }));
    let p2 = ok(&core, "photo_store", json!({ "name": "b.jpg", "data": b64(&jpeg(2)) }));
    ok(&core, "txn_add", json!({ "txn_id": id, "photos": [p1] }));
    let t = ok(&core, "txn_add", json!({ "txn_id": id, "photos": [p2], "note": "Customer paid by bank transfer", "party": "Bilal Ahmed 0300-1234567" }));
    assert_eq!(t["photos"].as_array().unwrap().len(), 2);
    assert_eq!(t["party"], "Bilal Ahmed 0300-1234567");
    assert_eq!(t["party_original"], "Bilal");
    assert_eq!(t["extras"].as_array().unwrap().len(), 2);
    assert_eq!(t["total"], s["total"], "money on the sale does not change");
    assert!(err(&core, "txn_add", json!({ "txn_id": id })).contains("Nothing"));
}

#[test]
fn chassis_numbers_must_be_different() {
    let dir = tempfile::tempdir().unwrap();
    let core = new_shop(dir.path());
    let cat = ok(&core, "category_create", json!({ "name": "Scooter" }))["id"].as_i64().unwrap();
    let a = ok(&core, "item_save", json!({ "category_id": cat, "name": "Honda CD70", "tracking": "unique", "identifier": "CD-555" }))["item"]["id"].as_i64().unwrap();
    for same in ["CD-555", "cd-555", " CD 555 ", "CD555", "cd_555"] {
        let e = err(&core, "item_save", json!({ "category_id": cat, "name": "Other bike", "tracking": "unique", "identifier": same }));
        assert!(e.contains("already used") && e.contains("Honda CD70"), "{same}: {e}");
    }
    ok(&core, "item_save", json!({ "category_id": cat, "name": "Honda 125", "tracking": "unique", "identifier": "CD-556" }));
    ok(&core, "item_save", json!({ "id": a, "category_id": cat, "name": "Honda CD70 red", "tracking": "unique", "identifier": "CD 555" }));
    assert_eq!(ok(&core, "identifier_check", json!({ "identifier": "cd555" }))["free"], false);
    assert_eq!(ok(&core, "identifier_check", json!({ "identifier": "cd555", "except": a }))["free"], true);
}

#[test]
fn sale_details_any_number_some_printed() {
    let dir = tempfile::tempdir().unwrap();
    let core = new_shop(dir.path());
    let (_, desk) = setup_desks(&core);
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "lines": [{ "item_id": desk, "qty": 2, "unit_price": 100 }] }));
    let s = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-03-02", "party": "Bilal",
        "details": [{ "name": "Phone", "value": "0300-1234567", "print": true }, { "name": "CNIC", "value": "35202-1234567-1" }, { "name": "", "value": "" }],
        "lines": [{ "item_id": desk, "qty": 1, "unit_price": 200 }] }));
    assert_eq!(s["info"].as_array().unwrap().len(), 2);
    assert_eq!(s["info"][0]["print"], true);
    assert_eq!(s["info"][1]["print"], false);
    let t = ok(&core, "txn_add", json!({ "txn_id": s["id"], "details": [{ "name": "Warranty", "value": "6 months", "print": true }] }));
    assert_eq!(t["info"].as_array().unwrap().len(), 3);
    assert!(err(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-03-02", "details": [{ "name": "Phone", "value": "" }], "lines": [{ "item_id": desk, "qty": 1, "unit_price": 200 }] })).contains("Phone"));
    let names = ok(&core, "detail_names", json!({}));
    assert!(names.as_array().unwrap().iter().any(|n| n == "Phone"));
    let db = rusqlite::Connection::open(dir.path().join("shop.db")).unwrap();
    assert!(db.execute("DELETE FROM txn_details", []).is_err());
}

#[test]
fn old_receipts_open_the_same_after_every_upgrade() {
    let t = tempfile::tempdir().unwrap();
    let today = Core::new(t.path(), "0.1.7");
    today.open();
    ok(&today, "shop_create", json!({ "shop_name": "Old Shop", "currency_symbol": "Rs" }));
    let (_, desk) = setup_desks(&today);
    ok(&today, "purchase_post", json!({ "client_token": tok(), "business_date": "2020-01-05", "party": "Ali Traders", "lines": [{ "item_id": desk, "qty": 5, "unit_price": 800000 }] }));
    let p = ok(&today, "photo_store", json!({ "name": "cnic.jpg", "data": b64(&jpeg(4)) }));
    let sale = ok(&today, "sale_post", json!({ "client_token": tok(), "business_date": "2020-02-01", "party": "Bilal", "discount": 100000, "photos": [p],
        "details": [{ "name": "Phone", "value": "0300-1234567", "print": true }], "lines": [{ "item_id": desk, "qty": 2, "unit_price": 1200000 }] }));
    let id = sale["id"].as_i64().unwrap();
    today.close();
    drop(today);
    let mut future_steps: Vec<Migration> = MIGRATIONS.to_vec();
    future_steps.push(Migration { version: pos_core::db::latest_version() + 1, name: "a future update", sql: "CREATE TABLE future_feature(id INTEGER PRIMARY KEY); ALTER TABLE items ADD COLUMN future_col TEXT;" });
    let later = Core::with_migrations(t.path(), "9.9.9", future_steps);
    assert_eq!(later.open()["state"], "ready");
    ok(&later, "settings_set", json!({ "shop_name": "New Name", "currency_symbol": "PKR" }));
    let again = ok(&later, "txn_get", json!({ "id": id }));
    for k in ["number", "business_date", "party", "subtotal", "discount", "total", "lines", "snapshot", "photos", "info"] {
        assert_eq!(again[k], sale[k], "{k} changed after the update");
    }
    assert_eq!(again["snapshot"]["shop_name"], "Old Shop", "receipt keeps the shop name it was printed with");
    let p2 = ok(&later, "photo_store", json!({ "name": "bill.jpg", "data": b64(&jpeg(9)) }));
    let added = ok(&later, "txn_add", json!({ "txn_id": id, "photos": [p2], "note": "Scanned the old paper bill" }));
    assert_eq!(added["photos"].as_array().unwrap().len(), 2);
    assert_eq!(added["total"], sale["total"]);
}

#[test]
fn saved_photos_can_never_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let core = new_shop(dir.path());
    let cat = ok(&core, "category_create", json!({ "name": "Scooter" }))["id"].as_i64().unwrap();
    let p = ok(&core, "photo_store", json!({ "name": "bike.jpg", "data": b64(&jpeg(3)) }));
    let id = ok(&core, "item_save", json!({ "category_id": cat, "name": "Vespa", "add_photos": [p] }))["item"]["id"].as_i64().unwrap();
    let got = ok(&core, "item_get", json!({ "id": id }));
    let pid = got["photos"][0]["id"].as_i64().unwrap();
    let e = err(&core, "item_save", json!({ "id": id, "category_id": cat, "name": "Vespa", "archive_photo_ids": [pid] }));
    assert!(e.contains("cannot be removed"));
    let db = rusqlite::Connection::open(dir.path().join("shop.db")).unwrap();
    assert!(db.execute("UPDATE photos SET archived_at='x'", []).is_err());
    assert!(db.execute("UPDATE photos SET file='photos/other.jpg'", []).is_err());
    assert!(db.execute("DELETE FROM photos", []).is_err());
    assert_eq!(ok(&core, "item_get", json!({ "id": id }))["photos"].as_array().unwrap().len(), 1);
}

#[test]
fn field_type_can_change_and_values_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let core = new_shop(dir.path());
    let cat = ok(&core, "category_create", json!({ "name": "Bikes" }))["id"].as_i64().unwrap();
    let f = ok(&core, "field_create", json!({ "category_id": cat, "name": "Model", "kind": "int" }));
    let fid = f["id"].as_i64().unwrap();
    let key = fid.to_string();
    let a = ok(&core, "item_save", json!({ "category_id": cat, "name": "Bike A", "values": { key.clone(): 2019 } }))["item"]["id"].as_i64().unwrap();
    ok(&core, "item_save", json!({ "category_id": cat, "name": "Bike B", "values": { key.clone(): 2021 } }));
    let e = err(&core, "item_save", json!({ "category_id": cat, "name": "Bike C", "values": { key.clone(): "CD-70 2022" } }));
    assert!(e.contains("takes a whole number") && e.contains("Change"), "{e}");
    ok(&core, "field_update", json!({ "id": fid, "patch": { "kind": "text" } }));
    assert_eq!(ok(&core, "item_get", json!({ "id": a }))["values"][&key], "2019", "old number kept as text");
    ok(&core, "item_save", json!({ "category_id": cat, "name": "Bike C", "values": { key.clone(): "CD-70 2022" } }));
    let back = err(&core, "field_update", json!({ "id": fid, "patch": { "kind": "int" } }));
    assert!(back.contains("CD-70 2022") && back.contains("Bike C"), "{back}");
    assert_eq!(ok(&core, "item_get", json!({ "id": a }))["values"][&key], "2019", "refused change leaves values as they were");
    let m = ok(&core, "field_create", json!({ "category_id": cat, "name": "Paid", "kind": "money" }))["id"].as_i64().unwrap();
    ok(&core, "item_save", json!({ "id": a, "category_id": cat, "name": "Bike A", "values": { m.to_string(): 120050 } }));
    ok(&core, "field_update", json!({ "id": m, "patch": { "kind": "text" } }));
    assert_eq!(ok(&core, "item_get", json!({ "id": a }))["values"][&m.to_string()], "1200.50");
    ok(&core, "field_update", json!({ "id": m, "patch": { "kind": "money" } }));
    assert_eq!(ok(&core, "item_get", json!({ "id": a }))["values"][&m.to_string()], 120050);
}

#[test]
fn tractor_setup_adds_fields_once_and_models_can_be_added() {
    let dir = tempfile::tempdir().unwrap();
    let core = new_shop(dir.path());
    let r = ok(&core, "tractor_setup", json!({}));
    assert_eq!(r["fields_added"], 11);
    assert_eq!(ok(&core, "tractor_setup", json!({}))["fields_added"], 0, "running it again changes nothing");
    let cat = r["category_id"].as_i64().unwrap();
    let fields = ok(&core, "field_list", json!({ "category_id": cat }));
    let model = fields.as_array().unwrap().iter().find(|f| f["name"] == "Model").unwrap().clone();
    let mid = model["id"].as_i64().unwrap();
    let it = ok(&core, "item_save", json!({ "category_id": cat, "name": "MF 240 red", "tracking": "unique", "identifier": "MF240-0001", "values": { mid.to_string(): "MF 240" } }))["item"]["id"].as_i64().unwrap();
    let mut opts: Vec<Value> = model["options"].as_array().unwrap().clone();
    opts.push(json!("MF 260 Turbo"));
    ok(&core, "field_update", json!({ "id": mid, "patch": { "options": opts } }));
    ok(&core, "item_save", json!({ "category_id": cat, "name": "MF 260", "tracking": "unique", "identifier": "MF260-0002", "values": { mid.to_string(): "MF 260 Turbo" } }));
    assert_eq!(ok(&core, "item_get", json!({ "id": it }))["values"][&mid.to_string()], "MF 240");
    ok(&core, "item_save", json!({ "category_id": cat, "name": "No model yet", "tracking": "unique" }));
    let ch = fields.as_array().unwrap().iter().find(|f| f["name"] == "Chassis number").unwrap()["id"].as_i64().unwrap().to_string();
    let en = fields.as_array().unwrap().iter().find(|f| f["name"] == "Engine number").unwrap()["id"].as_i64().unwrap().to_string();
    let t1 = ok(&core, "item_save", json!({ "category_id": cat, "name": "T1", "tracking": "unique", "values": { ch.clone(): "MF-001", en.clone(): "E-77" } }))["item"]["id"].as_i64().unwrap();
    assert!(err(&core, "item_save", json!({ "category_id": cat, "name": "T2", "tracking": "unique", "values": { ch.clone(): "mf 001" } })).contains("T1"));
    assert!(err(&core, "item_save", json!({ "category_id": cat, "name": "T3", "tracking": "unique", "values": { en.clone(): "E77" } })).contains("T1"));
    ok(&core, "item_save", json!({ "id": t1, "category_id": cat, "name": "T1 renamed", "tracking": "unique", "values": { ch.clone(): "MF-001" } }));
    assert_eq!(ok(&core, "item_search", json!({ "text": "T2" }))["total"], 0, "a refused item is not saved");
}

#[test]
fn automatic_second_backup_folder_without_choosing_anything() {
    let dir = tempfile::tempdir().unwrap();
    let auto = dir.path().join("C-ShopPOS Backups");
    let core = new_shop(&dir.path().join("data"));
    ok(&core, "backup_now", json!({ "deep": false }));
    assert_eq!(ok(&core, "backup_status", json!({}))["due"], false);
    core.set_auto_backup_dir(Some(auto.clone()));
    assert_eq!(ok(&core, "backup_status", json!({}))["due"], true, "an empty automatic folder makes a backup due straight away");
    let (_, desk) = setup_desks(&core);
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "lines": [{ "item_id": desk, "qty": 3, "unit_price": 100 }] }));
    ok(&core, "backup_now", json!({ "deep": false }));
    let st = ok(&core, "backup_status", json!({}));
    assert_eq!(st["dest_chosen"], false);
    assert_eq!(st["auto_dir"], auto.display().to_string());
    let found = ok(&core, "restore_find", json!({ "path": auto.display().to_string() }));
    assert!(found.as_array().is_some_and(|a| !a.is_empty()), "automatic folder made and holds a checked backup");
    core.close();
    drop(core);
    std::fs::remove_dir_all(dir.path().join("data")).unwrap();
    let fresh = Core::new(&dir.path().join("new-pc"), "1.0.0-test");
    fresh.open();
    let snap = found[0]["path"].as_str().unwrap();
    ok(&fresh, "restore_apply", json!({ "path": snap }));
    assert_eq!(ok(&fresh, "item_search", json!({ "text": "Desk" }))["rows"][0]["stock"], 3, "shop comes back from the automatic folder even after the data folder was deleted");
}

#[test]
fn guarantors_on_sales_can_be_added_later_and_never_removed() {
    let dir = tempfile::tempdir().unwrap();
    let core = new_shop(dir.path());
    let (_, desk) = setup_desks(&core);
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "lines": [{ "item_id": desk, "qty": 3, "unit_price": 100 }] }));
    assert_eq!(ok(&core, "settings_get", json!({}))["receipt_guarantors"], 2, "2 guarantor boxes on the slip by default");
    let s = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-03-02", "party": "Ahsan",
        "guarantors": [{ "name": "Ghulam Sarwar", "cnic": "35202-1111111-1" }, { "name": "", "cnic": "" }],
        "lines": [{ "item_id": desk, "qty": 1, "unit_price": 200 }] }));
    assert_eq!(s["guarantors"].as_array().unwrap().len(), 1, "empty guarantor rows are not saved");
    assert_eq!(s["snapshot"]["receipt_guarantors"], 2);
    let none = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-03-02", "lines": [{ "item_id": desk, "qty": 1, "unit_price": 200 }] }));
    assert_eq!(none["guarantors"], json!([]), "a sale without guarantors still saves and prints");
    let t = ok(&core, "txn_add", json!({ "txn_id": s["id"], "guarantors": [{ "name": "Akram", "cnic": "35202-2222222-2" }, { "name": "Bashir" }] }));
    assert_eq!(t["guarantors"].as_array().unwrap().len(), 3, "more guarantors can be added after the sale");
    assert_eq!(t["total"], s["total"]);
    let db = rusqlite::Connection::open(dir.path().join("shop.db")).unwrap();
    assert!(db.execute("DELETE FROM txn_guarantors", []).is_err());
    assert!(db.execute("UPDATE txn_guarantors SET name='x'", []).is_err());
}

#[test]
fn parties_partial_payment_balance_and_reminder() {
    let dir = tempfile::tempdir().unwrap();
    let core = new_shop(dir.path());
    let (_, desk) = setup_desks(&core);
    ok(&core, "purchase_post", json!({ "client_token": tok(), "business_date": "2026-03-01", "lines": [{ "item_id": desk, "qty": 6, "unit_price": 6000000 }] }));
    let s = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-11-01", "party": "Ahsan",
        "payment": { "received": 5000000, "phone": "0344-4450512" },
        "lines": [{ "item_id": desk, "qty": 1, "unit_price": 10000000 }] }));
    assert_eq!(s["payment"]["received"], 5000000);
    assert_eq!(s["payment"]["remaining"], 5000000, "100,000 sale, 50,000 paid, 50,000 remaining");
    let pid = s["payment"]["party_id"].as_i64().unwrap();
    let p = ok(&core, "party_get", json!({ "id": pid }));
    assert_eq!(p["balance"], 5000000);
    assert_eq!(p["phone"], "0344-4450512");
    assert_eq!(p["reminder"]["due_date"], "2026-12-01", "reminder 30 days after the sale by default");
    assert_eq!(ok(&core, "reminders_due", json!({ "today": "2026-11-30" })).as_array().unwrap().len(), 0);
    let due = ok(&core, "reminders_due", json!({ "today": "2026-12-01" }));
    assert_eq!(due[0]["name"], "Ahsan");
    assert_eq!(due[0]["balance"], 5000000);
    ok(&core, "party_entry", json!({ "client_token": "pay1", "party_id": pid, "business_date": "2026-12-05", "kind": "got", "amount": 2000000, "note": "cash" }));
    let again = ok(&core, "party_entry", json!({ "client_token": "pay1", "party_id": pid, "business_date": "2026-12-05", "kind": "got", "amount": 2000000 }));
    assert_eq!(again["balance"], 3000000, "pressing save twice records the payment once");
    assert_eq!(again["reminder"]["due_date"], "2027-01-04", "reminder moves 30 days after the last entry");
    ok(&core, "settings_set", json!({ "reminder_days": 15 }));
    let p2 = ok(&core, "party_entry", json!({ "client_token": "pay2", "party_id": pid, "business_date": "2026-12-10", "kind": "got", "amount": 3000000 }));
    assert_eq!(p2["balance"], 0);
    assert!(p2["reminder"].is_null(), "fully paid closes the reminder");
    let s2 = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-12-11", "party": "ahsan",
        "payment": { "received": 0, "remind_days": 7 }, "lines": [{ "item_id": desk, "qty": 1, "unit_price": 9000000 }] }));
    assert_eq!(s2["payment"]["party_id"], pid, "same customer name joins the same account");
    assert_eq!(ok(&core, "party_get", json!({ "id": pid }))["reminder"]["due_date"], "2026-12-18");
    let paid_full = ok(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-12-11", "party": "Cash buyer", "payment": { "received": 1000 }, "lines": [{ "item_id": desk, "qty": 1, "unit_price": 1000 }] }));
    assert!(paid_full["payment"].is_null(), "fully paid sale without an account does not make a party");
    assert!(err(&core, "sale_post", json!({ "client_token": tok(), "business_date": "2026-12-11", "lines": [{ "item_id": desk, "qty": 1, "unit_price": 1000 }], "payment": { "received": 500 } })).contains("customer name"));
    let list = ok(&core, "party_list", json!({ "q": "" }));
    assert_eq!(list["will_get"], 9000000);
    let db = rusqlite::Connection::open(dir.path().join("shop.db")).unwrap();
    assert!(db.execute("DELETE FROM party_entries", []).is_err());
    assert!(db.execute("UPDATE party_entries SET amount=1", []).is_err());
    assert!(db.execute("DELETE FROM parties", []).is_err());
}
