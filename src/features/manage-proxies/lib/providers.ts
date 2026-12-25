import type { ProxyEntry } from "../../../entities/proxy";
import type { Settings } from "../../../entities/settings";

export type ProxyProviderId = "kookeey" | "cliproxy" | "proxy1024";

export type GatewayPreset = {
  value: string;
  en: string;
  zh: string;
};

export const KOOKEEY_GATEWAYS: readonly GatewayPreset[] = [
  { value: "gate.kookeey.info:1000", en: "gate.kookeey.info (default)", zh: "gate.kookeey.info（默认网关）" },
  { value: "gate-hk.kookeey.info:1000", en: "gate-hk.kookeey.info (East Asia)", zh: "gate-hk.kookeey.info（东亚优化）" },
  { value: "gate-us.kookeey.info:1000", en: "gate-us.kookeey.info (US/Canada)", zh: "gate-us.kookeey.info（美加优化）" },
  { value: "gate-sea.kookeey.info:1000", en: "gate-sea.kookeey.info (Southeast Asia)", zh: "gate-sea.kookeey.info（东南亚优化）" },
  { value: "gate-eu.kookeey.info:1000", en: "gate-eu.kookeey.info (Europe)", zh: "gate-eu.kookeey.info（欧洲优化）" },
  { value: "gate-au.kookeey.info:1000", en: "gate-au.kookeey.info (Australia)", zh: "gate-au.kookeey.info（澳洲优化）" },
  { value: "gate-in.kookeey.info:1000", en: "gate-in.kookeey.info (South Asia)", zh: "gate-in.kookeey.info（南亚优化）" },
  { value: "gate-th.kookeey.info:1000", en: "gate-th.kookeey.info (Thailand)", zh: "gate-th.kookeey.info（泰国优化）" },
  { value: "gate-th2.kookeey.info:1000", en: "gate-th2.kookeey.info (Thailand 2)", zh: "gate-th2.kookeey.info（泰国优化 2）" },
  { value: "gate-gb.kookeey.info:1000", en: "gate-gb.kookeey.info (UK)", zh: "gate-gb.kookeey.info（英国优化）" },
  { value: "gate-jp.kookeey.info:1000", en: "gate-jp.kookeey.info (Japan)", zh: "gate-jp.kookeey.info（日本优化）" },
];

export const CLIPROXY_GATEWAYS: readonly GatewayPreset[] = [
  { value: "us.cliproxy.io:3010", en: "us.cliproxy.io:3010 (Americas/Europe)", zh: "us.cliproxy.io:3010（欧美转发）" },
  { value: "us2.cliproxy.io:3010", en: "us2.cliproxy.io:3010 (Americas/Europe)", zh: "us2.cliproxy.io:3010（欧美转发）" },
  { value: "sg.cliproxy.io:3010", en: "sg.cliproxy.io:3010 (Singapore)", zh: "sg.cliproxy.io:3010（新加坡转发）" },
  { value: "sg2.cliproxy.io:3010", en: "sg2.cliproxy.io:3010 (Singapore)", zh: "sg2.cliproxy.io:3010（新加坡转发）" },
  { value: "us.cliproxy.io:443", en: "us.cliproxy.io:443 (Americas/Europe)", zh: "us.cliproxy.io:443（欧美转发）" },
  { value: "us2.cliproxy.io:443", en: "us2.cliproxy.io:443 (Americas/Europe)", zh: "us2.cliproxy.io:443（欧美转发）" },
  { value: "sg.cliproxy.io:443", en: "sg.cliproxy.io:443 (Singapore super)", zh: "sg.cliproxy.io:443（新加坡超级转发）" },
  { value: "sg2.cliproxy.io:443", en: "sg2.cliproxy.io:443 (Singapore super)", zh: "sg2.cliproxy.io:443（新加坡超级转发）" },
];

export const PROXY1024_GATEWAYS: readonly GatewayPreset[] = [
  { value: "us.1024proxy.io:3000", en: "us.1024proxy.io:3000 (Americas/Europe)", zh: "us.1024proxy.io:3000（欧美转发）" },
  { value: "hk.1024proxy.io:3000", en: "hk.1024proxy.io:3000 (Southeast Asia)", zh: "hk.1024proxy.io:3000（东南亚转发）" },
];

export const DEFAULT_RANDOM_OS_POOL = ["macOS", "Windows"] as const;
const VALID_OS = new Set(["macOS", "Windows", "Linux"]);

export function normalizeOsPool(pool?: readonly string[] | null): string[] {
  const valid = (pool ?? DEFAULT_RANDOM_OS_POOL).filter((o) => VALID_OS.has(o));
  return valid.length > 0 ? [...new Set(valid)] : [...DEFAULT_RANDOM_OS_POOL];
}

export function gatewayOptions(provider: ProxyProviderId, current: string, lang: string): { value: string; label: string }[] {
  const list = provider === "kookeey" ? KOOKEEY_GATEWAYS : provider === "cliproxy" ? CLIPROXY_GATEWAYS : PROXY1024_GATEWAYS;
  const items = current && !list.some((g) => g.value === current)
    ? [...list, { value: current, en: `${current} (custom)`, zh: `${current}（自定义）` }]
    : [...list];
  return items.map((g) => ({ value: g.value, label: lang === "zh" ? g.zh : g.en }));
}

export function defaultGatewayOf(provider: ProxyProviderId, s?: Settings | null): string {
  if (provider === "kookeey") return s?.kookeey_gateway || KOOKEEY_GATEWAYS[0].value;
  if (provider === "cliproxy") return s?.cliproxy_gateway || CLIPROXY_GATEWAYS[0].value;
  return s?.proxy1024_gateway || PROXY1024_GATEWAYS[0].value;
}

export function hasProviderCredentials(provider: ProxyProviderId, s?: Settings | null): boolean {
  if (!s) return false;
  if (provider === "kookeey") return Boolean(s.kookeey_uid && s.kookeey_secuser && s.kookeey_secpass);
  if (provider === "cliproxy") return Boolean(s.cliproxy_username && s.cliproxy_password);
  return Boolean(s.proxy1024_username && s.proxy1024_password);
}

function parseGateway(gw: string, fallbackPort: number): { host: string; port: number } {
  const [host, p] = gw.split(":");
  return { host: (host ?? "").trim(), port: Number(p) || fallbackPort };
}

function randomDigits(len: number): string {
  const bytes = crypto.getRandomValues(new Uint8Array(len));
  let out = "";
  for (const b of bytes) out += String(b % 10);
  return out;
}

function randomAlnum(len: number): string {
  const chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
  const bytes = crypto.getRandomValues(new Uint8Array(len));
  let out = "";
  for (const b of bytes) out += chars[b % chars.length];
  return out;
}

export type KookeeySessionMode = "sticky" | "rotating" | "timed";

export type GenerateProxyParams = {
  provider: ProxyProviderId;
  settings: Settings;
  gateway: string;
  country: string;
  region: string;
  city: string;
  namePrefix: string;
  count: number;
  kookeeyMode: KookeeySessionMode;
  kookeeyLifetime: boolean;
  kookeeyMinutes: number;
  resiSticky: boolean;
  resiMinutes: number;
};

export function buildGeneratedProxies(params: GenerateProxyParams): ProxyEntry[] {
  const { provider, settings, gateway, country, region, city, namePrefix, count } = params;
  const cc = country.toLowerCase() === "rand" ? "Rand" : country.toUpperCase();
  const out: ProxyEntry[] = [];

  if (provider === "kookeey") {
    const uid = settings.kookeey_uid ?? "";
    const secuser = settings.kookeey_secuser ?? "";
    const secpass = settings.kookeey_secpass ?? "";
    const { host, port } = parseGateway(gateway, 1000);
    let loc = cc;
    if (region) loc += `_${region}`;
    if (city) loc += `_city_${city}`;
    const n = params.kookeeyMode === "rotating" ? 1 : Math.max(1, Math.min(100, count));
    const mins = Math.max(1, params.kookeeyMinutes);
    for (let i = 0; i < n; i++) {
      const sid = params.kookeeyMode === "rotating" ? null : randomDigits(8);
      let username: string;
      let password: string;
      if (params.kookeeyMode === "sticky") {
        username = `${uid}-${secuser}-${loc}-session-${sid}${params.kookeeyLifetime ? `-life-${mins}m` : ""}`;
        password = secpass;
      } else if (params.kookeeyMode === "timed") {
        username = `${uid}-${secuser}`;
        password = `${secpass}-${loc}-${sid}-${mins}m`;
      } else {
        username = `${uid}-${secuser}`;
        password = `${secpass}-${loc}`;
      }
      out.push({
        id: "",
        name: namePrefix.trim() || `Kookeey-${cc}${sid ? `-${sid.slice(-4)}` : ""}`,
        kind: "socks5",
        host,
        port,
        username,
        password,
        country: cc,
        notes: `Kookeey ${params.kookeeyMode}, ${loc}, ${gateway}`,
      });
    }
    return out;
  }

  const label = provider === "cliproxy" ? "Cliproxy" : "1024Proxy";
  const baseUser = provider === "cliproxy" ? (settings.cliproxy_username ?? "") : (settings.proxy1024_username ?? "");
  const basePass = provider === "cliproxy" ? (settings.cliproxy_password ?? "") : (settings.proxy1024_password ?? "");
  const { host, port } = parseGateway(gateway, provider === "cliproxy" ? 3010 : 3000);
  const n = params.resiSticky ? Math.max(1, Math.min(100, count)) : 1;
  const mins = Math.max(1, Math.min(120, params.resiMinutes));
  const locText = [cc, region, city].filter(Boolean).join("/");
  for (let i = 0; i < n; i++) {
    const sid = params.resiSticky ? randomAlnum(8) : null;
    let username = `${baseUser}-region-${cc}`;
    if (region) username += `-st-${region}`;
    if (city) username += `-city-${city}`;
    if (sid) username += `-sid-${sid}-t-${mins}`;
    out.push({
      id: "",
      name: namePrefix.trim() || `${label}-${cc}${sid ? `-${sid.slice(-4)}` : ""}`,
      kind: "socks5",
      host,
      port,
      username,
      password: basePass,
      country: cc === "Rand" ? "" : cc,
      notes: `${label} ${params.resiSticky ? "sticky" : "rotating"}, ${locText}, ${gateway}`,
    });
  }
  return out;
}

export type KookeeyCountry = {
  code: string;
  name: string;
  regions: { code: string; name: string; cities: { code: string; name: string }[] }[];
};

export type ResiCountry = {
  code: string;
  en: string;
  zh?: string;
  states?: string[];
};

export type ResiCitiesMap = Record<string, Record<string, string[]>>;
