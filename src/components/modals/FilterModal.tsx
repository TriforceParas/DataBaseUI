import React, { useEffect, useMemo, useRef, useState } from 'react';
import { RiAddLine, RiCloseLine, RiDeleteBinLine } from 'react-icons/ri';
import { Portal } from '../common/Portal';
import styles from '../../styles/MainLayout.module.css';
import { type FilterGroup, type FilterNode, type FilterOperator } from '../../types';
import { countEnabledConditions, emptyFilterGroup, filterPredicatePreview } from '../../features/filters/filterModel';

const condition = (column = ''): FilterNode => ({
    kind: 'condition',
    value: {
        id: crypto.randomUUID(),
        enabled: true,
        column,
        operator: 'contains',
        value: '',
        value2: '',
        path: '',
    },
});

const OPERATORS: Array<{ value: FilterOperator; label: string }> = [
    ['equals', 'Equals'],
    ['not_equals', 'Does not equal'],
    ['contains', 'Contains'],
    ['not_contains', 'Does not contain'],
    ['starts_with', 'Starts with'],
    ['ends_with', 'Ends with'],
    ['greater_than', 'Greater than'],
    ['less_than', 'Less than'],
    ['greater_than_or_equal', 'Greater than or equal'],
    ['less_than_or_equal', 'Less than or equal'],
    ['is_null', 'Is null'],
    ['is_not_null', 'Is not null'],
    ['between', 'Between'],
    ['in_list', 'In list / enum values'],
    ['not_in_list', 'Not in list / enum values'],
    ['date_on', 'Date is'],
    ['date_before', 'Date before'],
    ['date_after', 'Date after'],
    ['json_path_equals', 'JSON path equals'],
].map(([value, label]) => ({ value: value as FilterOperator, label }));

const inputStyle: React.CSSProperties = {
    minWidth: 0,
    border: '1px solid var(--border-color)',
    borderRadius: 5,
    background: 'var(--bg-tertiary)',
    color: 'var(--text-primary)',
    padding: '6px 8px',
    fontSize: '0.76rem',
};

type GroupEditorProps = {
    group: FilterGroup;
    columns: string[];
    depth: number;
    onChange: (group: FilterGroup) => void;
    onRemove?: () => void;
};

const GroupEditor: React.FC<GroupEditorProps> = ({ group, columns, depth, onChange, onRemove }) => {
    const updateNode = (index: number, node: FilterNode) =>
        onChange({
            ...group,
            children: group.children.map((existing, current) => (current === index ? node : existing)),
        });
    const removeNode = (index: number) =>
        onChange({
            ...group,
            children: group.children.filter((_, current) => current !== index),
        });

    return (
        <div
            style={{
                border: '1px solid var(--border-color)',
                borderRadius: 7,
                padding: 8,
                marginTop: depth ? 8 : 0,
                background: depth ? 'var(--bg-primary)' : 'transparent',
            }}
        >
            <div style={{ display: 'flex', alignItems: 'center', gap: 7, marginBottom: 8 }}>
                <input
                    type="checkbox"
                    checked={group.enabled}
                    onChange={(event) => onChange({ ...group, enabled: event.target.checked })}
                />
                <span style={{ fontSize: '0.72rem', color: 'var(--text-secondary)' }}>
                    {depth ? 'Nested group' : 'Match'}
                </span>
                <select
                    style={inputStyle}
                    value={group.combinator}
                    onChange={(event) => onChange({ ...group, combinator: event.target.value as 'and' | 'or' })}
                >
                    <option value="and">ALL (AND)</option>
                    <option value="or">ANY (OR)</option>
                </select>
                <button
                    type="button"
                    className={styles.secondaryBtn}
                    onClick={() => onChange({ ...group, children: [...group.children, condition(columns[0])] })}
                >
                    <RiAddLine /> Condition
                </button>
                {depth < 3 && (
                    <button
                        type="button"
                        className={styles.secondaryBtn}
                        onClick={() =>
                            onChange({
                                ...group,
                                children: [...group.children, { kind: 'group', value: emptyFilterGroup() }],
                            })
                        }
                    >
                        <RiAddLine /> Group
                    </button>
                )}
                {onRemove && (
                    <button
                        type="button"
                        onClick={onRemove}
                        title="Remove group"
                        style={{
                            marginLeft: 'auto',
                            border: 0,
                            background: 'transparent',
                            color: '#ef4444',
                            cursor: 'pointer',
                        }}
                    >
                        <RiDeleteBinLine />
                    </button>
                )}
            </div>
            {group.children.map((node, index) =>
                node.kind === 'group' ? (
                    <GroupEditor
                        key={node.value.id}
                        group={node.value}
                        columns={columns}
                        depth={depth + 1}
                        onChange={(value) => updateNode(index, { kind: 'group', value })}
                        onRemove={() => removeNode(index)}
                    />
                ) : (
                    <div
                        key={node.value.id}
                        style={{
                            display: 'grid',
                            gridTemplateColumns: '22px 1fr 1.2fr 1fr 1fr 28px',
                            gap: 6,
                            alignItems: 'center',
                            marginBottom: 7,
                            opacity: node.value.enabled ? 1 : 0.55,
                        }}
                    >
                        <input
                            type="checkbox"
                            checked={node.value.enabled}
                            onChange={(event) =>
                                updateNode(index, {
                                    kind: 'condition',
                                    value: { ...node.value, enabled: event.target.checked },
                                })
                            }
                        />
                        <select
                            style={inputStyle}
                            value={node.value.column}
                            onChange={(event) =>
                                updateNode(index, {
                                    kind: 'condition',
                                    value: { ...node.value, column: event.target.value },
                                })
                            }
                        >
                            {columns.map((column) => (
                                <option key={column}>{column}</option>
                            ))}
                        </select>
                        <select
                            style={inputStyle}
                            value={node.value.operator}
                            onChange={(event) =>
                                updateNode(index, {
                                    kind: 'condition',
                                    value: { ...node.value, operator: event.target.value as FilterOperator },
                                })
                            }
                        >
                            {OPERATORS.map((operator) => (
                                <option key={operator.value} value={operator.value}>
                                    {operator.label}
                                </option>
                            ))}
                        </select>
                        {node.value.operator === 'json_path_equals' ? (
                            <input
                                style={inputStyle}
                                value={node.value.path}
                                placeholder="profile.name"
                                onChange={(event) =>
                                    updateNode(index, {
                                        kind: 'condition',
                                        value: { ...node.value, path: event.target.value },
                                    })
                                }
                            />
                        ) : node.value.operator === 'between' ? (
                            <input
                                style={inputStyle}
                                value={node.value.value}
                                placeholder="Lower value"
                                onChange={(event) =>
                                    updateNode(index, {
                                        kind: 'condition',
                                        value: { ...node.value, value: event.target.value },
                                    })
                                }
                            />
                        ) : (
                            <span />
                        )}
                        {!['is_null', 'is_not_null', 'between'].includes(node.value.operator) && (
                            <input
                                style={inputStyle}
                                type={node.value.operator.startsWith('date_') ? 'date' : 'text'}
                                value={node.value.value}
                                placeholder={node.value.operator.includes('list') ? 'one, two, three' : 'Value'}
                                onChange={(event) =>
                                    updateNode(index, {
                                        kind: 'condition',
                                        value: { ...node.value, value: event.target.value },
                                    })
                                }
                            />
                        )}
                        {node.value.operator === 'between' && (
                            <input
                                style={inputStyle}
                                value={node.value.value2}
                                placeholder="Upper value"
                                onChange={(event) =>
                                    updateNode(index, {
                                        kind: 'condition',
                                        value: { ...node.value, value2: event.target.value },
                                    })
                                }
                            />
                        )}
                        <button
                            type="button"
                            onClick={() => removeNode(index)}
                            title="Remove condition"
                            style={{ border: 0, background: 'transparent', color: '#ef4444', cursor: 'pointer' }}
                        >
                            <RiCloseLine />
                        </button>
                    </div>
                )
            )}
        </div>
    );
};

interface FilterModalProps {
    isOpen: boolean;
    onClose: () => void;
    columns: string[];
    filters: FilterGroup;
    onApply: (filters: FilterGroup) => void;
    dbType: 'postgres' | 'mysql' | 'sqlite';
    anchorRef?: React.RefObject<HTMLButtonElement | null>;
}

export const FilterModal: React.FC<FilterModalProps> = ({
    isOpen,
    onClose,
    columns,
    filters,
    onApply,
    dbType,
    anchorRef,
}) => {
    const [local, setLocal] = useState<FilterGroup>(filters);
    const panelRef = useRef<HTMLDivElement>(null);
    useEffect(() => {
        if (isOpen)
            setLocal(
                filters.children.length
                    ? structuredClone(filters)
                    : { ...emptyFilterGroup(), children: [condition(columns[0])] }
            );
    }, [isOpen, filters, columns]);

    const position = useMemo(() => {
        const rect = anchorRef?.current?.getBoundingClientRect();
        return { top: rect ? rect.bottom + 8 : 80, left: rect ? Math.min(rect.left, window.innerWidth - 780) : 80 };
    }, [anchorRef]);
    if (!isOpen) return null;

    return (
        <Portal>
            <div
                ref={panelRef}
                role="dialog"
                aria-label="Advanced filter builder"
                style={{
                    position: 'fixed',
                    ...position,
                    zIndex: 5000,
                    width: 760,
                    maxWidth: 'calc(100vw - 32px)',
                    maxHeight: 'calc(100vh - 120px)',
                    overflow: 'auto',
                    padding: 12,
                    border: '1px solid var(--border-color)',
                    borderRadius: 9,
                    background: 'var(--bg-secondary)',
                    boxShadow: '0 12px 36px rgba(0,0,0,.45)',
                }}
            >
                <div style={{ display: 'flex', alignItems: 'center', marginBottom: 10 }}>
                    <strong>Advanced filter builder</strong>
                    <span style={{ marginLeft: 10, color: 'var(--text-tertiary)', fontSize: '0.72rem' }}>
                        {countEnabledConditions(local)} active conditions
                    </span>
                    <button
                        onClick={onClose}
                        style={{
                            marginLeft: 'auto',
                            border: 0,
                            background: 'transparent',
                            color: 'var(--text-primary)',
                            cursor: 'pointer',
                        }}
                    >
                        <RiCloseLine />
                    </button>
                </div>
                <GroupEditor group={local} columns={columns} depth={0} onChange={setLocal} />
                <div style={{ marginTop: 9, color: 'var(--text-tertiary)', fontSize: '0.7rem' }}>
                    {dbType === 'postgres' &&
                        'PostgreSQL capability: JSON/JSONB paths use #>>; dates and enum/list values remain bound parameters.'}
                    {dbType === 'mysql' &&
                        'MySQL capability: JSON paths use JSON_EXTRACT; dates and enum/list values remain bound parameters.'}
                    {dbType === 'sqlite' &&
                        'SQLite capability: JSON paths use json_extract and require SQLite JSON functions; dates and list values remain bound parameters.'}
                </div>
                <div
                    style={{
                        marginTop: 10,
                        padding: 8,
                        borderRadius: 6,
                        background: 'var(--bg-primary)',
                        color: 'var(--text-secondary)',
                        font: '0.72rem monospace',
                        whiteSpace: 'normal',
                        wordBreak: 'break-word',
                    }}
                >
                    <strong>Parameterized predicate preview</strong>
                    <div style={{ marginTop: 5 }}>{filterPredicatePreview(local)}</div>
                    <div style={{ marginTop: 4, opacity: 0.7 }}>
                        Values are always bound separately and never inserted into SQL text.
                    </div>
                </div>
                <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 10 }}>
                    <button className={styles.secondaryBtn} onClick={onClose}>
                        Cancel
                    </button>
                    <button
                        className={styles.primaryBtn}
                        onClick={() => {
                            onApply(local);
                            onClose();
                        }}
                    >
                        Apply filter
                    </button>
                </div>
            </div>
        </Portal>
    );
};
