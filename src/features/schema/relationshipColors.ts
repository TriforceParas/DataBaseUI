const RELATIONSHIP_PALETTE = [
    '#2563eb',
    '#dc2626',
    '#059669',
    '#d97706',
    '#7c3aed',
    '#db2777',
    '#0891b2',
    '#65a30d',
    '#ea580c',
    '#4f46e5',
    '#0d9488',
    '#c026d3',
    '#b91c1c',
    '#0284c7',
    '#9333ea',
    '#15803d',
    '#ca8a04',
    '#e11d48',
] as const;

export const stableStringHash = (value: string) => {
    let hash = 0x811c9dc5;
    for (let index = 0; index < value.length; index += 1) {
        hash ^= value.charCodeAt(index);
        hash = Math.imul(hash, 0x01000193);
    }
    return hash >>> 0;
};

const overflowColor = (index: number) => {
    const overflowIndex = index - RELATIONSHIP_PALETTE.length;
    const hue = Math.round((overflowIndex * 137.508 + 24) % 360);
    const lightness = 42 + (Math.floor(overflowIndex / 360) % 3) * 8;
    return `hsl(${hue} 72% ${lightness}%)`;
};

/**
 * Gives every referenced table.column identity one color. All foreign keys
 * targeting that identity share it, while different identities remain distinct.
 */
export const buildReferencedKeyColorMap = (referencedKeys: Iterable<string>) => {
    const keys = Array.from(new Set(Array.from(referencedKeys, (key) => key.toLowerCase()))).sort((left, right) =>
        left.localeCompare(right)
    );
    const availablePaletteIndices = new Set(RELATIONSHIP_PALETTE.map((_, index) => index));
    const colors = new Map<string, string>();

    keys.forEach((key, index) => {
        if (availablePaletteIndices.size > 0) {
            const baseIndex = stableStringHash(key) % RELATIONSHIP_PALETTE.length;
            let selectedIndex = baseIndex;
            for (let attempt = 0; attempt < RELATIONSHIP_PALETTE.length; attempt += 1) {
                const candidate = (baseIndex + attempt * 7) % RELATIONSHIP_PALETTE.length;
                if (availablePaletteIndices.has(candidate)) {
                    selectedIndex = candidate;
                    break;
                }
            }
            availablePaletteIndices.delete(selectedIndex);
            colors.set(key, RELATIONSHIP_PALETTE[selectedIndex]);
        } else {
            colors.set(key, overflowColor(index));
        }
    });

    return colors;
};
