import { describe, expect, it } from 'vitest';
import { formatLastOpened, formatShortAgo, parseSqliteUtc } from './relativeTime';

// Thursday, Nov 26 2026, 15:00 local time.
const now = new Date(2026, 10, 26, 15, 0);
const minutesAgo = (minutes: number) => new Date(now.getTime() - minutes * 60_000);

describe('relative time labels', () => {
    it('parses SQLite UTC timestamps and rejects junk', () => {
        expect(parseSqliteUtc('2026-11-26 10:00:00')?.getTime()).toBe(Date.UTC(2026, 10, 26, 10, 0, 0));
        expect(parseSqliteUtc(undefined)).toBeNull();
        expect(parseSqliteUtc('not a date')).toBeNull();
    });

    it('formats short list labels', () => {
        expect(formatShortAgo(minutesAgo(0.5), now)).toBe('Just now');
        expect(formatShortAgo(minutesAgo(12), now)).toBe('12 min ago');
        expect(formatShortAgo(minutesAgo(120), now)).toBe('2 h ago');
        expect(formatShortAgo(new Date(2026, 10, 25, 17, 30), now)).toBe('Yesterday');
        expect(formatShortAgo(new Date(2026, 10, 23, 9, 0), now)).toBe('Mon');
        expect(formatShortAgo(new Date(2026, 10, 12, 9, 0), now)).toBe('Nov 12');
        expect(formatShortAgo(new Date(2025, 10, 12, 9, 0), now)).toBe('Nov 12, 2025');
    });

    it('formats the Continue sentence', () => {
        expect(formatLastOpened(minutesAgo(1), now)).toBe('Last opened 1 minute ago');
        expect(formatLastOpened(minutesAgo(12), now)).toBe('Last opened 12 minutes ago');
        expect(formatLastOpened(minutesAgo(180), now)).toBe('Last opened 3 hours ago');
        expect(formatLastOpened(new Date(2026, 10, 25, 17, 30), now)).toBe('Last opened yesterday');
        expect(formatLastOpened(new Date(2026, 10, 23, 9, 0), now)).toBe('Last opened on Monday');
        expect(formatLastOpened(new Date(2026, 10, 12, 9, 0), now)).toBe('Last opened on Nov 12');
    });

    it('treats a timestamp slightly in the future as just now', () => {
        expect(formatShortAgo(minutesAgo(-2), now)).toBe('Just now');
    });
});
