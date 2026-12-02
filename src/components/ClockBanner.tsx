import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { isTauri } from "../api";
import { useApp } from "../ui";

type Check = { zone: string; zone_ok: boolean; zone_changed: boolean; offset: number | null; windows: boolean };

function howMuch(sec: number): string {
  const a = Math.abs(sec);
  if (a >= 86400) return `${Math.round(a / 86400)} day(s)`;
  if (a >= 3600) return `${Math.round(a / 3600)} hour(s)`;
  return `${Math.round(a / 60)} minute(s)`;
}

export default function ClockBanner() {
  const { settings, toast } = useApp();
  const [c, setC] = useState<Check | null>(null);
  const [busy, setBusy] = useState(false);
  const auto = settings.auto_timezone !== false;
  const check = async () => {
    try {
      const r = await invoke<Check>("clock_check", { autoZone: auto });
      setC(r);
      if (r.zone_changed) toast("Computer time zone set to Pakistan (Karachi)");
      return r;
    } catch {
      return null;
    }
  };
  useEffect(() => {
    if (isTauri) check();
  }, [auto]);
  if (!c || !c.windows || c.offset === null || Math.abs(c.offset) <= 120) return null;
  const fix = async () => {
    setBusy(true);
    try {
      await invoke("clock_fix", { offset: c.offset });
      toast("Windows will ask for permission. Press Yes.", "info");
      for (let i = 0; i < 12; i++) {
        await new Promise((r) => setTimeout(r, 5000));
        const r = await check();
        if (r && r.offset !== null && Math.abs(r.offset) <= 120) {
          toast("Computer clock fixed. It will now stay correct by itself.");
          break;
        }
      }
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="alert alert-error banner no-print" data-testid="clock-banner">
      <span>
        This computer's clock is wrong by about {howMuch(c.offset)} ({c.offset > 0 ? "behind" : "ahead"}). Sales and receipts would get the wrong date and time.
      </span>
      <button className="btn btn-small" onClick={fix} disabled={busy} data-testid="clock-fix">
        {busy ? "Fixing..." : "Fix the clock now"}
      </button>
    </div>
  );
}
