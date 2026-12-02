import { confirmDialog } from '../components/common/dialogService';

const SENSITIVE_COLUMN_PATTERNS: ReadonlyArray<RegExp> = [
    /(^|_)(password|passwd|pwd|passphrase)($|_)/i,
    /(^|_)(secret|token|api_?key|access_?key|private_?key)($|_)/i,
    /(^|_)(ssn|social_?security|national_?id|tax_?id)($|_)/i,
    /(^|_)(credit_?card|card_?number|cvv|cvc|iban|routing_?number|bank_?account)($|_)/i,
    /(^|_)(email|phone|mobile|date_?of_?birth|dob)($|_)/i,
];

export const findSensitiveColumns = (columns: readonly string[]): string[] =>
    columns.filter((column) => SENSITIVE_COLUMN_PATTERNS.some((pattern) => pattern.test(column.trim())));

export const writeProtectedClipboard = async (
    text: string,
    columns: readonly string[],
    confirmCopy: (message: string) => boolean | Promise<boolean> = (message) =>
        confirmDialog({ title: 'Copy sensitive data?', message, confirmLabel: 'Copy anyway' })
): Promise<boolean> => {
    const sensitiveColumns = findSensitiveColumns(columns);
    if (
        sensitiveColumns.length > 0 &&
        !(await confirmCopy(
            `The selection includes likely sensitive fields: ${sensitiveColumns.join(', ')}.\n\nCopy them to the system clipboard? DB+ will clear this value after 60 seconds if it has not changed.`
        ))
    ) {
        return false;
    }

    await navigator.clipboard.writeText(text);
    if (sensitiveColumns.length > 0) {
        window.setTimeout(() => {
            void navigator.clipboard
                .readText()
                .then((current) => (current === text ? navigator.clipboard.writeText('') : undefined))
                .catch(() => undefined);
        }, 60_000);
    }
    return true;
};
