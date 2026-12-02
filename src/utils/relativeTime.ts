/** Relative "last opened" labels for the welcome screen. */

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** Parses SQLite's `YYYY-MM-DD HH:MM:SS` UTC timestamps. Null when missing or invalid. */
export const parseSqliteUtc = (value?: string | null): Date | null => {
    if (!value) return null;
    const date = new Date(`${value.trim().replace(' ', 'T')}Z`);
    return Number.isNaN(date.getTime()) ? null : date;
};

const startOfDay = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();

/** Whole calendar days between two dates in local time (DST-safe). */
const calendarDaysBetween = (earlier: Date, later: Date) => Math.round((startOfDay(later) - startOfDay(earlier)) / DAY);

const plural = (count: number, unit: string) => `${count} ${unit}${count === 1 ? '' : 's'}`;

/** Compact label for lists: "Just now", "5 min ago", "2 h ago", "Yesterday", "Mon", "Nov 12". */
export const formatShortAgo = (date: Date, now: Date = new Date()): string => {
    const elapsed = now.getTime() - date.getTime();
    if (elapsed < MINUTE) return 'Just now';
    if (elapsed < HOUR) return `${Math.floor(elapsed / MINUTE)} min ago`;
    const days = calendarDaysBetween(date, now);
    if (days <= 0) return `${Math.floor(elapsed / HOUR)} h ago`;
    if (days === 1) return 'Yesterday';
    if (days < 7) return date.toLocaleDateString('en-US', { weekday: 'short' });
    return date.toLocaleDateString('en-US', {
        month: 'short',
        day: 'numeric',
        ...(date.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' }),
    });
};

/** Sentence above the Continue card: "Last opened 12 minutes ago", "Last opened yesterday", … */
export const formatLastOpened = (date: Date, now: Date = new Date()): string => {
    const elapsed = now.getTime() - date.getTime();
    if (elapsed < MINUTE) return 'Opened just now';
    if (elapsed < HOUR) return `Last opened ${plural(Math.floor(elapsed / MINUTE), 'minute')} ago`;
    const days = calendarDaysBetween(date, now);
    if (days <= 0) return `Last opened ${plural(Math.floor(elapsed / HOUR), 'hour')} ago`;
    if (days === 1) return 'Last opened yesterday';
    if (days < 7) return `Last opened on ${date.toLocaleDateString('en-US', { weekday: 'long' })}`;
    return `Last opened on ${date.toLocaleDateString('en-US', {
        month: 'short',
        day: 'numeric',
        ...(date.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' }),
    })}`;
};
