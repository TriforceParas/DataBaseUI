import React from 'react';
import styles from '../../styles/ConnectionHelpers.module.css';
import type { SupabaseEndpoint } from '../../features/connections/connectionUrl';

interface SupabaseGuideProps {
    endpoint: SupabaseEndpoint | null;
    projectRef: string | null;
    hasTlsProfile: boolean;
    readOnly: boolean;
    onManageVault: () => void;
}

const ENDPOINT_TEXT: Record<SupabaseEndpoint, string> = {
    direct: 'Direct connection. Supabase serves these over IPv6 only unless the project has the IPv4 add-on; if your network has no IPv6, use the Session pooler host instead.',
    'session-pooler':
        'Session pooler (IPv4). Use the username postgres.<project-ref> shown in Supabase’s connection settings.',
    'transaction-pooler':
        'Transaction pooler. DB+ disables prepared-statement caching for this endpoint; read-only profiles require the session pooler. Use the username postgres.<project-ref>.',
};

/** Inline checklist shown while editing a Supabase connection. */
export const SupabaseGuide: React.FC<SupabaseGuideProps> = ({
    endpoint,
    projectRef,
    hasTlsProfile,
    readOnly,
    onManageVault,
}) => (
    <div className={styles.guide} role="note" aria-label="Supabase setup">
        <strong className={styles.guideTitle}>Supabase</strong>
        <ul className={styles.guideList}>
            <li>
                {endpoint
                    ? ENDPOINT_TEXT[endpoint]
                    : 'Paste the connection string from Project Settings → Database, or enter the pooler host (<region>.pooler.supabase.com).'}
            </li>
            {projectRef && (
                <li>
                    Pooler username for this project: <code>postgres.{projectRef}</code>
                </li>
            )}
            <li>
                The database is usually <code>postgres</code>.
            </li>
            {!hasTlsProfile && (
                <li>
                    Supabase certificates are issued by Supabase’s own CA. Download it from Project Settings → Database
                    → SSL Configuration and add it as a TLS profile.{' '}
                    <button type="button" className={styles.linkButton} onClick={onManageVault}>
                        Open vault
                    </button>
                </li>
            )}
        </ul>
        {readOnly && endpoint === 'transaction-pooler' && (
            <div role="alert" className={`${styles.notice} ${styles.noticeError}`}>
                Read-only profiles cannot use the transaction pooler (port 6543). Use the session pooler on port 5432.
            </div>
        )}
    </div>
);
