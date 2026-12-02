import { useEffect, useState } from "react";
import { call, newToken } from "../api";
import { date, money, moneyInput, parseMoney, todayIso } from "../format";
import { Empty, ErrorBox, Label, Modal, go, useApp, useAsync } from "../ui";

export function BalanceText(props: { amount: number; big?: boolean }) {
  const a = props.amount;
  if (a === 0) return <span className="muted">Settled</span>;
  return (
    <span className={a > 0 ? "profit" : "loss"} data-testid="party-balance">
      {props.big ? <strong>{money(Math.abs(a))}</strong> : money(Math.abs(a))} <small>{a > 0 ? "Will get" : "Will give"}</small>
    </span>
  );
}

export default function PartiesPage() {
  const [q, setQ] = useState("");
  const [adding, setAdding] = useState(false);
  const list = useAsync(() => call("party_list", { q }), [q]);
  const today = todayIso();
  return (
    <div className="page">
      <div className="page-head">
        <h1>Parties</h1>
        <button className="btn btn-primary" onClick={() => setAdding(true)} data-testid="party-new">
          + New party
        </button>
      </div>
      {list.data && (
        <div className="cards">
          <div className="card stat">
            <span>You will get</span>
            <strong className="profit" data-testid="will-get">
              {money(list.data.will_get)}
            </strong>
            <small>Total others owe you</small>
          </div>
          <div className="card stat">
            <span>You will give</span>
            <strong className="loss" data-testid="will-give">
              {money(list.data.will_give)}
            </strong>
            <small>Total you owe others</small>
          </div>
        </div>
      )}
      <div className="card">
        <input className="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search by name, phone or ID card..." data-testid="party-search" />
      </div>
      <ErrorBox text={list.error} />
      {list.data && list.data.rows.length === 0 && <Empty>No parties yet. Press New party, or make a sale with an amount still to be paid.</Empty>}
      {list.data && list.data.rows.length > 0 && (
        <table className="table" data-testid="party-table">
          <thead>
            <tr>
              <th>Name</th>
              <th>Phone</th>
              <th>Last entry</th>
              <th>Reminder</th>
              <th className="num">Balance</th>
            </tr>
          </thead>
          <tbody>
            {list.data.rows.map((r: any) => (
              <tr key={r.id} className="click" onClick={() => go(`/party/${r.id}`)}>
                <td>
                  <strong>{r.name}</strong>
                  {r.cnic && <div className="muted small">{r.cnic}</div>}
                </td>
                <td>{r.phone}</td>
                <td>{r.last_date ? date(r.last_date) : ""}</td>
                <td className={r.due_date && r.due_date <= today ? "loss" : ""}>{r.due_date ? date(r.due_date) : ""}</td>
                <td className="num">
                  <BalanceText amount={r.balance} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {adding && <PartyForm onClose={() => setAdding(false)} onSaved={(p) => go(`/party/${p.id}`)} />}
    </div>
  );
}

function PartyForm(props: { party?: any; onClose: () => void; onSaved: (p: any) => void }) {
  const p = props.party ?? {};
  const [f, setF] = useState({ name: p.name ?? "", phone: p.phone ?? "", cnic: p.cnic ?? "", address: p.address ?? "", notes: p.notes ?? "" });
  const [error, setError] = useState("");
  const { toast } = useApp();
  const save = async () => {
    setError("");
    try {
      const r = await call("party_save", { id: p.id, ...f });
      toast(p.id ? "Party saved" : `"${r.name}" added`);
      props.onSaved(r);
      props.onClose();
    } catch (e: any) {
      setError(e.message);
    }
  };
  return (
    <Modal
      title={p.id ? "Edit party" : "New party"}
      onClose={props.onClose}
      footer={
        <>
          <button className="btn" onClick={props.onClose}>
            Cancel
          </button>
          <button className="btn btn-primary" onClick={save} data-testid="party-save">
            Save
          </button>
        </>
      }
    >
      <div className="stack">
        <Label text="Name" required>
          <input value={f.name} onChange={(e) => setF({ ...f, name: e.target.value })} autoFocus data-testid="party-name" />
        </Label>
        <div className="grid2">
          <Label text="Phone">
            <input value={f.phone} onChange={(e) => setF({ ...f, phone: e.target.value })} inputMode="tel" data-testid="party-phone" />
          </Label>
          <Label text="ID card no.">
            <input value={f.cnic} onChange={(e) => setF({ ...f, cnic: e.target.value })} data-testid="party-cnic" />
          </Label>
        </div>
        <Label text="Address">
          <input value={f.address} onChange={(e) => setF({ ...f, address: e.target.value })} />
        </Label>
        <Label text="Notes">
          <textarea rows={2} value={f.notes} onChange={(e) => setF({ ...f, notes: e.target.value })} />
        </Label>
        <ErrorBox text={error} />
      </div>
    </Modal>
  );
}

export function PartyPage(props: { id: number }) {
  const { data: p, error, reload } = useAsync(() => call("party_get", { id: props.id }), [props.id]);
  const { settings, toast } = useApp();
  const [entry, setEntry] = useState<"got" | "gave" | null>(null);
  const [edit, setEdit] = useState(false);
  const [due, setDue] = useState("");
  useEffect(() => setDue(p?.reminder?.due_date ?? ""), [p?.reminder?.due_date]);
  if (error) return <div className="page"><ErrorBox text={error} /></div>;
  if (!p) return <div className="page">Loading...</div>;
  const today = todayIso();
  return (
    <div className="page">
      <div className="page-head">
        <div>
          <h1 data-testid="party-title">{p.name}</h1>
          <div className="muted">
            {[p.phone, p.cnic, p.address].filter(Boolean).join(" · ")}
          </div>
        </div>
        <div className="row">
          <button className="btn btn-primary" onClick={() => setEntry("got")} data-testid="party-got">
            Received payment
          </button>
          <button className="btn" onClick={() => setEntry("gave")} data-testid="party-gave">
            Gave / sold on credit
          </button>
          <button className="btn" onClick={() => setEdit(true)}>
            Edit
          </button>
        </div>
      </div>
      <div className="cards">
        <div className="card stat">
          <span>Balance</span>
          <strong>
            <BalanceText amount={p.balance} big />
          </strong>
          <small>{p.balance > 0 ? "They still have to pay you" : p.balance < 0 ? "You still have to pay them" : "Nothing remaining"}</small>
        </div>
        <div className={`card stat ${p.reminder && p.reminder.due_date <= today ? "stat-warn" : ""}`} data-testid="party-reminder">
          <span>Payment reminder</span>
          {p.reminder ? (
            <>
              <strong className={p.reminder.due_date <= today ? "loss" : ""}>{date(p.reminder.due_date)}</strong>
              <div className="row">
                <input type="date" value={due} onChange={(e) => setDue(e.target.value)} data-testid="reminder-date" />
                <button
                  className="btn btn-small"
                  onClick={async () => {
                    await call("reminder_set", { party_id: p.id, due_date: due });
                    toast("Reminder changed");
                    reload();
                  }}
                  data-testid="reminder-save"
                >
                  Change
                </button>
                <button
                  className="btn btn-small"
                  onClick={async () => {
                    await call("reminder_done", { party_id: p.id });
                    toast("Reminder closed");
                    reload();
                  }}
                  data-testid="reminder-done"
                >
                  Done
                </button>
              </div>
            </>
          ) : (
            <>
              <strong className="muted">None</strong>
              {p.balance !== 0 && (
                <div className="row">
                  <input type="date" value={due} onChange={(e) => setDue(e.target.value)} data-testid="reminder-date" />
                  <button
                    className="btn btn-small"
                    disabled={!due}
                    onClick={async () => {
                      await call("reminder_set", { party_id: p.id, due_date: due });
                      toast("Reminder set");
                      reload();
                    }}
                  >
                    Set reminder
                  </button>
                </div>
              )}
            </>
          )}
        </div>
      </div>
      {p.notes && <div className="card">{p.notes}</div>}
      <div className="card">
        <h2>Account</h2>
        {p.entries.length === 0 ? (
          <Empty>No entries yet.</Empty>
        ) : (
          <table className="table" data-testid="party-entries">
            <thead>
              <tr>
                <th>Date</th>
                <th>Details</th>
                <th className="num">Gave</th>
                <th className="num">Received</th>
                <th className="num">Balance</th>
              </tr>
            </thead>
            <tbody>
              {p.entries.map((e: any) => (
                <tr key={e.id} className={e.txn_id ? "click" : ""} onClick={() => e.txn_id && go(`/txn/${e.txn_id}`)}>
                  <td>{date(e.business_date)}</td>
                  <td>{e.note || (e.kind === "got" ? "Payment" : "Credit")}</td>
                  <td className="num">{e.kind === "gave" ? money(e.amount) : ""}</td>
                  <td className="num profit">{e.kind === "got" ? money(e.amount) : ""}</td>
                  <td className="num">
                    <BalanceText amount={e.balance} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <p className="muted small">Entries cannot be deleted. To fix a mistake, add a new entry the other way.</p>
      </div>
      {entry && <EntryForm party={p} kind={entry} days={settings.reminder_days ?? 30} onClose={() => setEntry(null)} onDone={reload} />}
      {edit && <PartyForm party={p} onClose={() => setEdit(false)} onSaved={reload} />}
    </div>
  );
}

function EntryForm(props: { party: any; kind: "got" | "gave"; days: number; onClose: () => void; onDone: () => void }) {
  const { toast } = useApp();
  const [amount, setAmount] = useState(props.kind === "got" && props.party.balance > 0 ? moneyInput(props.party.balance) : "");
  const [day, setDay] = useState(todayIso());
  const [note, setNote] = useState("");
  const [days, setDays] = useState(String(props.days));
  const [error, setError] = useState("");
  const [token] = useState(newToken());
  const save = async () => {
    setError("");
    const a = parseMoney(amount);
    if (a === null || Number.isNaN(a) || a <= 0) return setError("Type the amount");
    try {
      await call("party_entry", { client_token: token, party_id: props.party.id, business_date: day, kind: props.kind, amount: a, note, remind_days: Number(days) || undefined });
      toast(props.kind === "got" ? "Payment saved" : "Entry saved");
      props.onDone();
      props.onClose();
    } catch (e: any) {
      setError(e.message);
    }
  };
  return (
    <Modal
      title={props.kind === "got" ? `Received payment from ${props.party.name}` : `Gave / sold on credit to ${props.party.name}`}
      onClose={props.onClose}
      footer={
        <>
          <button className="btn" onClick={props.onClose}>
            Cancel
          </button>
          <button className="btn btn-primary" onClick={save} data-testid="entry-save">
            Save
          </button>
        </>
      }
    >
      <div className="stack">
        <div className="grid2">
          <Label text="Amount">
            <input value={amount} onChange={(e) => setAmount(e.target.value)} inputMode="decimal" autoFocus data-testid="entry-amount" />
          </Label>
          <Label text="Date">
            <input type="date" value={day} onChange={(e) => setDay(e.target.value)} />
          </Label>
        </div>
        <Label text="Note (optional)">
          <input value={note} onChange={(e) => setNote(e.target.value)} placeholder="Like: cash, bank transfer, cheque no." data-testid="entry-note" />
        </Label>
        <Label text="Remind me after (days), if money is still remaining">
          <input value={days} onChange={(e) => setDays(e.target.value.replace(/\D/g, ""))} inputMode="numeric" style={{ width: 120 }} />
        </Label>
        <ErrorBox text={error} />
      </div>
    </Modal>
  );
}

export function ReminderBell() {
  const [items, setItems] = useState<any[]>([]);
  const [open, setOpen] = useState(false);
  const load = () => call<any[]>("reminders_due", { today: todayIso() }).then(setItems).catch(() => {});
  useEffect(() => {
    load();
    const t = setInterval(load, 60000);
    const on = () => load();
    window.addEventListener("hashchange", on);
    return () => {
      clearInterval(t);
      window.removeEventListener("hashchange", on);
    };
  }, []);
  return (
    <div className="bell-wrap">
      <button className={`bell ${items.length ? "bell-on" : ""}`} onClick={() => setOpen(!open)} aria-label="Payment reminders" data-testid="bell">
        <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
          <path d="M18 8a6 6 0 1 0-12 0c0 7-3 9-3 9h18s-3-2-3-9M13.7 21a2 2 0 0 1-3.4 0" />
        </svg>
        {items.length > 0 && (
          <span className="bell-count" data-testid="bell-count">
            {items.length}
          </span>
        )}
      </button>
      {open && (
        <div className="bell-menu" data-testid="bell-menu">
          <strong>Payment reminders</strong>
          {items.length === 0 && <div className="muted small">Nothing due today.</div>}
          {items.map((r) => (
            <button
              key={r.party_id}
              className="bell-item"
              onClick={() => {
                setOpen(false);
                go(`/party/${r.party_id}`);
              }}
            >
              <span>
                <b>{r.name}</b> {r.phone && <span className="muted small">{r.phone}</span>}
              </span>
              <span className="small">
                <BalanceText amount={r.balance} /> · <span className="muted">{date(r.due_date)}</span>
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
