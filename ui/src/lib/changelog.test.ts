import { describe, expect, it } from 'vitest';
import { parseChangelog, releasesBetween, spans } from './changelog';
import { compareVersions } from './version';

const MD = `# Changelog

Intro text.

## [Unreleased]

### Added

- Not yet.

## [1.1.0] - 2027-02-01

### Added

- Rainbow palette, with \`--palette\`
  continued on a second line.

### Fixed

- **Important**: a [link](https://example.com) fix.

## [1.0.0] - 2026-12-21

> A quote that is not an item.

### Added

- First release.
`;

describe('parseChangelog', () => {
  const releases = parseChangelog(MD);

  it('reads releases, groups and items, skipping Unreleased', () => {
    expect(releases.map((r) => r.version)).toEqual(['1.1.0', '1.0.0']);
    expect(releases[0]?.date).toBe('2027-02-01');
    expect(releases[0]?.groups.map((g) => g.title)).toEqual(['Added', 'Fixed']);
    expect(releases[0]?.groups[0]?.items[0]).toEqual([
      { text: 'Rainbow palette, with ' },
      { text: '--palette', code: true },
      { text: ' continued on a second line.' },
    ]);
    expect(releases[1]?.groups[0]?.items).toHaveLength(1);
  });

  it('keeps link text and strong text', () => {
    expect(spans('**Important**: a [link](https://x.y) fix.')).toEqual([
      { text: 'Important', strong: true },
      { text: ': a link fix.' },
    ]);
  });

  it('picks the releases between two versions, newest first', () => {
    expect(releasesBetween(releases, '1.0.0').map((r) => r.version)).toEqual(['1.1.0']);
    expect(releasesBetween(releases, '0.9.0', '1.1.0').map((r) => r.version)).toEqual(['1.1.0', '1.0.0']);
    expect(releasesBetween(releases, null, '1.0.0').map((r) => r.version)).toEqual(['1.0.0']);
  });
});

describe('compareVersions', () => {
  it('orders versions numerically', () => {
    expect(compareVersions('1.10.0', '1.9.3')).toBe(1);
    expect(compareVersions('v1.0.0', '1.0.0')).toBe(0);
    expect(compareVersions('1.0.0-beta.1', '1.0.0')).toBe(-1);
    expect(compareVersions('0.9.0', '1.0.0')).toBe(-1);
  });
});
