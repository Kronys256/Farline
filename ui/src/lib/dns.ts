/*
 * Custom DNS input: one or two public IP literals. The manager validates them
 * again (crates/ipc); this only gives the user an early, precise message.
 */

export type DnsParse = { ok: true; servers: string[] } | { ok: false; invalid?: string };

const IPV4 = /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/;

function isPublicIpv4(ip: string): boolean {
  if (!IPV4.test(ip)) return false;
  const [a = 0, b = 0] = ip.split('.').map(Number);
  if (a === 0 || a === 10 || a === 127 || a >= 224) return false;
  if (a === 169 && b === 254) return false;
  if (a === 172 && b >= 16 && b <= 31) return false;
  if (a === 192 && b === 168) return false;
  if (a === 100 && b >= 64 && b <= 127) return false;
  return true;
}

function isPublicIpv6(ip: string): boolean {
  if (!/^[0-9a-f:]+$/i.test(ip) || !ip.includes(':')) return false;
  if ((ip.match(/::/g) ?? []).length > 1) return false;
  const groups = ip.split(':');
  if (groups.length > 8 || groups.some((g) => g.length > 4)) return false;
  if (!ip.includes('::') && groups.length !== 8) return false;
  const first = parseInt(groups[0] || '0', 16);
  // Global unicast is 2000::/3.
  return first >= 0x2000 && first <= 0x3fff;
}

export function parseDnsList(text: string): DnsParse {
  const items = text
    .split(/[\s,;]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  if (items.length === 0) return { ok: false };
  if (items.length > 2) return { ok: false, invalid: items.slice(2).join(', ') };
  const invalid = items.find((ip) => !isPublicIpv4(ip) && !isPublicIpv6(ip));
  if (invalid) return { ok: false, invalid };
  return { ok: true, servers: items };
}
