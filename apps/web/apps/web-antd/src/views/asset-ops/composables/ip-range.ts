/**
 * IP 段表达式的轻量前端解析（与后端 parse_ip_expression 同口径）：
 * 单 IP / CIDR / 范围（a.b.c.d-e.f.g.h 或末段短式 a.b.c.d-50），分隔符
 * 分号（半/全角）、逗号（半/全角）、换行。用于 IP 段配置页的行级 diff
 * （按数值区间等值匹配，兼容同一网段的 CIDR / 范围两种写法）。
 * 无法解析的行被静默跳过（后端保存时会给出明确报错）。
 */
export interface IpRangeEntry {
  end: number;
  expr: string;
  start: number;
}

function ipToU32(ip: string): number | null {
  const parts = ip.trim().split('.');
  if (parts.length !== 4) return null;
  let value = 0;
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) return null;
    const n = Number(part);
    if (n > 255) return null;
    value = value * 256 + n;
  }
  return value >>> 0;
}

export function parseIpRanges(text: string): IpRangeEntry[] {
  const entries: IpRangeEntry[] = [];
  for (const token of text
    .split(/[;,，；\n\r]/)
    .map((item) => item.trim())
    .filter(Boolean)) {
    let start: number;
    let end: number;
    if (token.includes('-')) {
      const [left, right] = token.split('-');
      if (left === undefined || right === undefined) continue;
      const base = ipToU32(left);
      if (base === null) continue;
      const rightTrim = right.trim();
      if (rightTrim.includes('.')) {
        const parsed = ipToU32(rightTrim);
        if (parsed === null) continue;
        end = parsed;
      } else {
        const last = Number(rightTrim);
        if (!Number.isInteger(last) || last < 0 || last > 255) continue;
        end = ((base & 0xff_ff_ff_00) | last) >>> 0;
      }
      start = base;
      if (end < start) continue;
    } else if (token.includes('/')) {
      const [addr, prefixRaw] = token.split('/');
      if (addr === undefined || prefixRaw === undefined) continue;
      const ip = ipToU32(addr);
      const prefix = Number(prefixRaw);
      if (ip === null || !Number.isInteger(prefix) || prefix < 0 || prefix > 32)
        continue;
      const mask =
        prefix === 0 ? 0 : ((0xff_ff_ff_ff << (32 - prefix)) >>> 0);
      start = (ip & mask) >>> 0;
      end = (start | (~mask >>> 0)) >>> 0;
    } else {
      const ip = ipToU32(token);
      if (ip === null) continue;
      start = ip;
      end = ip;
    }
    entries.push({ end, expr: token, start });
  }
  return entries;
}

/** 与后端 usable_bounds 同口径的可分配范围：CIDR 常规段挖掉网络/广播
 * 地址；/31、/32 与范围、单 IP 写法全段可用。 */
export function usableRange(entry: IpRangeEntry): [number, number] {
  const parts = entry.expr.split('/');
  if (parts.length === 2) {
    const prefix = Number(parts[1]);
    if (Number.isInteger(prefix) && prefix < 31) {
      return [entry.start + 1, entry.end - 1];
    }
  }
  return [entry.start, entry.end];
}
