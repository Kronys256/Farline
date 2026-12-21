/*
 * Reads CHANGELOG.md (Keep a Changelog): one release per `## [x.y.z] - date`,
 * groups under `### Added`, `### Fixed`..., items as `- ` bullets. Shown by the
 * update and "What's new" dialogs; anything else in the file is left out.
 */
import { compareVersions } from './version';

/** A piece of an item: plain, `code` or **strong** text. */
export interface Span {
  text: string;
  code?: boolean;
  strong?: boolean;
}

export interface ChangeGroup {
  /** As written (`Added`); the dialogs translate the usual ones. */
  title: string;
  items: Span[][];
}

export interface Release {
  version: string;
  date?: string;
  groups: ChangeGroup[];
}

/** `code`, **strong** and [links](url) (kept as their text). */
export function spans(line: string): Span[] {
  const out: Span[] = [];
  const text = line.replace(/\[([^\]]+)\]\([^)]*\)/g, '$1');
  for (const part of text.split(/(`[^`]+`|\*\*[^*]+\*\*)/)) {
    if (!part) continue;
    if (part.startsWith('`') && part.endsWith('`')) out.push({ text: part.slice(1, -1), code: true });
    else if (part.startsWith('**') && part.endsWith('**')) out.push({ text: part.slice(2, -2), strong: true });
    else out.push({ text: part });
  }
  return out;
}

export function parseChangelog(markdown: string): Release[] {
  const releases: Release[] = [];
  let release: Release | undefined;
  let group: ChangeGroup | undefined;
  let item: string[] | undefined;
  const flush = () => {
    if (item && group) group.items.push(spans(item.join(' ')));
    item = undefined;
  };
  for (const raw of markdown.split(/\r?\n/)) {
    const line = raw.trimEnd();
    const head = /^## \[([^\]]+)\](?:\s*-\s*(\S+))?/.exec(line);
    if (head) {
      flush();
      group = undefined;
      if (head[1]?.toLowerCase() === 'unreleased') {
        release = undefined;
        continue;
      }
      release = { version: head[1] as string, date: head[2], groups: [] };
      releases.push(release);
      continue;
    }
    if (!release) continue;
    const sub = /^### (.+)/.exec(line);
    if (sub) {
      flush();
      group = { title: (sub[1] as string).trim(), items: [] };
      release.groups.push(group);
      continue;
    }
    const bullet = /^\s*[-*] (.+)/.exec(line);
    if (bullet && group) {
      flush();
      item = [(bullet[1] as string).trim()];
    } else if (item && /^\s{2,}\S/.test(line)) {
      item.push(line.trim());
    } else {
      flush();
    }
  }
  flush();
  return releases.filter((r) => r.groups.some((g) => g.items.length));
}

/** Releases newer than `after` (exclusive) up to `upTo` (inclusive), newest first. */
export function releasesBetween(releases: Release[], after: string | null | undefined, upTo?: string): Release[] {
  return releases
    .filter((r) => (!after || compareVersions(r.version, after) > 0) && (!upTo || compareVersions(r.version, upTo) <= 0))
    .sort((a, b) => compareVersions(b.version, a.version));
}
