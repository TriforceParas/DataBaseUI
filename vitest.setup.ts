import '@testing-library/jest-dom';

/**
 * Node 26 ships its own experimental `localStorage`/`sessionStorage` globals, which shadow jsdom's
 * and are unusable without a backing file (`localStorage.clear` is not a function). Replace any
 * broken storage with a small in-memory implementation so tests behave the same on every Node.
 */
class MemoryStorage implements Storage {
    private readonly items = new Map<string, string>();

    get length() {
        return this.items.size;
    }
    clear() {
        this.items.clear();
    }
    getItem(key: string) {
        return this.items.get(key) ?? null;
    }
    key(index: number) {
        return Array.from(this.items.keys())[index] ?? null;
    }
    removeItem(key: string) {
        this.items.delete(key);
    }
    setItem(key: string, value: string) {
        this.items.set(key, String(value));
    }
    [name: string]: unknown;
}

const storageWorks = (name: 'localStorage' | 'sessionStorage') => {
    try {
        return typeof globalThis[name]?.clear === 'function';
    } catch {
        return false;
    }
};

for (const name of ['localStorage', 'sessionStorage'] as const) {
    if (!storageWorks(name)) {
        Object.defineProperty(globalThis, name, { configurable: true, value: new MemoryStorage() });
    }
}
