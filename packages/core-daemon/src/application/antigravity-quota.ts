import { execFile } from "node:child_process";
import type { AccountQuota } from "@agenthub/schemas";
import type { AgentInstance } from "@agenthub/domain";
import { CoreError } from "../errors.js";

type Row = Record<string, unknown>;
const obj = (v: unknown): Row => typeof v === "object" && v !== null && !Array.isArray(v) ? v as Row : {};
function text(v: Row, ...keys: string[]): string | undefined {
  for (const k of keys) if (typeof v[k] === "string" && (v[k] as string).trim()) return (v[k] as string).trim();
}
function resetTime(value: unknown): string | undefined {
  const n = typeof value === "number" ? value : typeof value === "string" && /^\d+$/.test(value) ? Number(value) : undefined;
  const ms = n !== undefined && n > 0 ? (n >= 1e11 ? n : n * 1000) : typeof value === "string" && /^\d{4}-\d{2}-\d{2}T/.test(value) ? Date.parse(value) : NaN;
  return Number.isFinite(new Date(ms).getTime()) ? new Date(ms).toISOString() : undefined;
}
function remaining(v: Row, camel: string, snake: string): unknown {
  const inner = obj(v.remaining);
  return v[camel] ?? v[snake] ?? inner[camel] ?? inner[snake] ?? (inner.case === camel ? inner.value : undefined);
}
export function parseAntigravityUsage(value: unknown): AccountQuota {
  const report = obj(value), command = obj(report.command), groups = obj(command.data).groups;
  if (report.status !== "SUCCESS" || command.name !== "usage" || !Array.isArray(groups))
    throw new Error("Invalid native Antigravity quota report");
  const windows: AccountQuota["windows"] = [], counts: NonNullable<AccountQuota["counts"]> = [];
  groups.forEach((raw, index) => {
    const group = obj(raw);
    if (!Array.isArray(group.buckets)) return;
    const pool = text(group, "displayName","display_name","name");
    for (const rawBucket of group.buckets) {
      const b = obj(rawBucket), id = text(b,"bucketId","bucket_id","id");
      if (!id || b.disabled === true) continue;
      const span = (text(b,"window") ?? id).toLowerCase().replace(/[ -]/g,"_");
      const windowMinutes = ["5h","five_hour","five_hours","session"].includes(span) ? 300 : ["7d","seven_days","seven_day","week","weekly"].includes(span) ? 10080 : undefined;
      const label = [pool, windowMinutes ? undefined : text(b,"displayName","display_name","name") ?? id].filter(Boolean).join(" · ") || undefined;
      const row = { id: `agy:${index}:${id}`, label, windowMinutes, resetsAt: resetTime(b.resetTime ?? b.reset_time) };
      const f = remaining(b,"remainingFraction","remaining_fraction"), n = remaining(b,"remainingCount","remaining_count");
      if (typeof f === "number" && f >= 0 && f <= 1) windows.push({ ...row, usedPercent: Math.round((1-f)*1e8)/1e6 });
      else if ((typeof n === "number" && Number.isSafeInteger(n) && n >= 0) || (typeof n === "string" && /^\d{1,32}$/.test(n)))
        counts.push({ ...row, remainingQuota: String(n) });
    }
  });
  return { windows, ...(counts.length ? { counts } : {}), ...(!windows.length && !counts.length ? { unavailableReason: "no_data" as const } : {}) };
}
const failure = () => new CoreError("IPC_INTERNAL_ERROR", { reason: "The native Antigravity CLI could not return subscription limits" });
export async function readAntigravityQuota(agent: AgentInstance, inputEnv: Record<string,string>): Promise<AccountQuota> {
  if (agent.providerId !== "antigravity" || !agent.executable || agent.profile || agent.baseArgs.length ||
      agent.providerOptions?.loginProfileDirectory || agent.providerOptions?.baseUrl || agent.providerOptions?.accountGateway) throw failure();
  const env = {...inputEnv};
  for (const key of Object.keys(env)) {
    if (!["GEMINI_API_KEY","GOOGLE_API_KEY","AGY_ADC_AUTH","GOOGLE_APPLICATION_CREDENTIALS","GOOGLE_GEMINI_BASE_URL"].includes(key.toUpperCase())) continue;
    if (env[key] && agent.providerOptions?.nativeLogin !== true) throw failure();
    delete env[key];
  }
  return new Promise((resolve,reject) => {
    const executable = process.platform === "win32" && agent.executable.toLowerCase() === "agy" ? "agy.exe" : agent.executable;
    if (process.platform === "win32" && /\.(?:bat|cmd|ps1)$/i.test(executable)) return reject(failure());
    const child = execFile(executable, ["usage","--json"], { env, encoding:"utf8", shell:false, timeout:12_000, maxBuffer:512*1024, windowsHide:true },
      (error, stdout, stderr) => {
        if (error) {
          if (/unknown command|unrecognized command|unknown flag/i.test(stderr)) return resolve({ windows:[],unavailableReason:"unsupported_cli" });
          if (/not logged in|not signed in|authentication required/i.test(stderr)) return resolve({ windows:[],unavailableReason:"sign_in" });
          return reject(failure());
        }
        try { resolve(parseAntigravityUsage(JSON.parse(stdout))); } catch { reject(failure()); }
      });
    child.stdin?.end();
  });
}
