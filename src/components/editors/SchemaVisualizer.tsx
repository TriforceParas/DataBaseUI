import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
    ReactFlow,
    BaseEdge,
    EdgeLabelRenderer,
    Background,
    Controls,
    ControlButton,
    MiniMap,
    useNodesState,
    useEdgesState,
    Node,
    Edge,
    Handle,
    Position,
    MarkerType,
    EdgeProps,
    useInternalNode,
    useNodeId,
    useUpdateNodeInternals
} from '@xyflow/react';
import '@xyflow/react/dist/style.css';
import dagre from 'dagre';
import { ColumnSchema } from '../../types/index';

// ... (imports remain)
import { RiKey2Line, RiLink, RiTableLine, RiArrowDownSLine, RiArrowUpSLine, RiDownloadLine } from 'react-icons/ri';

const TABLE_NODE_WIDTH = 240;
const TABLE_HEADER_HEIGHT = 44;
const TABLE_ROW_HEIGHT = 28;

// Dagre layout helper
const getLayoutedElements = (nodes: Node[], edges: Edge[], direction = 'LR') => {
    const dagreGraph = new dagre.graphlib.Graph();
    dagreGraph.setDefaultEdgeLabel(() => ({}));

    dagreGraph.setGraph({
        rankdir: direction,
        nodesep: 55,
        ranksep: 145,
        edgesep: 24,
        marginx: 45,
        marginy: 45
    });

    nodes.forEach((node) => {
        const columns = (node.data?.columns as ColumnSchema[] | undefined) ?? [];
        const connectedColumns =
            (node.data?.connectedColumns as string[] | undefined) ?? [];
        const collapsedRows =
            categorizeColumns(columns, false, connectedColumns).visibleColumns.length;
        const nodeHeight =
            TABLE_HEADER_HEIGHT +
            (collapsedRows * TABLE_ROW_HEIGHT) +
            (columns.length > collapsedRows ? 27 : 0);
        dagreGraph.setNode(node.id, {
            width: TABLE_NODE_WIDTH,
            height: Math.max(nodeHeight, 72),
        });
    });

    edges.forEach((edge) => {
        dagreGraph.setEdge(edge.source, edge.target);
    });

    dagre.layout(dagreGraph);

    const layoutedNodes = nodes.map((node) => {
        const nodeWithPosition = dagreGraph.node(node.id);
        return {
            ...node,
            position: {
                x: nodeWithPosition.x - TABLE_NODE_WIDTH / 2,
                y: nodeWithPosition.y - nodeWithPosition.height / 2,
            },
        };
    });

    return { nodes: layoutedNodes, edges };
};

interface SchemaVisualizerProps {
    tables: string[];
    tableSchemas: Record<string, ColumnSchema[]>;
    onTableClick?: (tableName: string) => void;
    onDownload?: () => void;
    theme?: string;
}

// Helper to categorize columns - collapsed by default (shows only PKs and FKs)
const categorizeColumns = (
    columns: ColumnSchema[],
    expanded: boolean,
    connectedColumns: string[] = [],
) => {
    const pks: ColumnSchema[] = [];
    const fks: ColumnSchema[] = [];
    const endpoints: ColumnSchema[] = [];
    const others: ColumnSchema[] = [];
    const connectedColumnNames = new Set(
        connectedColumns.map((column) => column.toLowerCase()),
    );

    columns.forEach(col => {
        const isPK = col.is_primary_key;
        const isFK = !!col.foreign_key;

        if (isPK) pks.push(col);
        else if (isFK) fks.push(col);
        else if (connectedColumnNames.has(col.name.toLowerCase())) endpoints.push(col);
        else others.push(col);
    });

    return {
        visibleColumns: expanded
            ? [...pks, ...fks, ...endpoints, ...others]
            : [...pks, ...fks, ...endpoints],
        hiddenCount: expanded ? 0 : others.length
    };
};

type HandleSide = 'left' | 'right';
type ColumnHandleSides = Record<string, HandleSide[]>;

const TableHandles = ({
    columns,
    sourceHandleSides,
    targetHandleSides,
}: {
    columns: ColumnSchema[];
    sourceHandleSides: ColumnHandleSides;
    targetHandleSides: ColumnHandleSides;
}) => {
    return (
        <>
            {columns.map((col, idx) => {
                const isPK = col.is_primary_key;
                const isFK = !!col.foreign_key;
                const topOffset =
                    TABLE_HEADER_HEIGHT +
                    (idx * TABLE_ROW_HEIGHT) +
                    (TABLE_ROW_HEIGHT / 2);
                const sourceSides = sourceHandleSides[col.name] ?? (isFK ? ['right'] : []);
                const targetSides = targetHandleSides[col.name] ?? ['left'];

                return (
                    <React.Fragment key={`handles-${col.name}`}>
                        {targetSides.map((side) => (
                            <Handle
                                key={`${col.name}-target-${side}`}
                                type="target"
                                position={side === 'left' ? Position.Left : Position.Right}
                                id={`${col.name}-target-${side}`}
                                style={{
                                    top: topOffset,
                                    ...(side === 'left' ? { left: -1 } : { right: -1 }),
                                    background: isPK ? '#eab308' : '#64748b',
                                    width: 8,
                                    height: 8,
                                    border: '1px solid var(--bg-secondary)',
                                    opacity: isPK ? 1 : 0.3
                                }}
                            />
                        ))}
                        {sourceSides.map((side) => (
                            <Handle
                                key={`${col.name}-source-${side}`}
                                type="source"
                                position={side === 'left' ? Position.Left : Position.Right}
                                id={`${col.name}-source-${side}`}
                                style={{
                                    top: topOffset,
                                    ...(side === 'left' ? { left: -1 } : { right: -1 }),
                                    background: '#3b82f6',
                                    width: 8,
                                    height: 8,
                                    border: '1px solid var(--bg-secondary)'
                                }}
                            />
                        ))}
                    </React.Fragment>
                );
            })}
        </>
    );
};

const ColumnRow = ({ col, isLast }: { col: ColumnSchema, isLast: boolean }) => {
    const isPK = col.is_primary_key;
    const isFK = !!col.foreign_key;

    return (
        <div
            style={{
                padding: '0.4rem 0.75rem',
                fontSize: '0.75rem',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '0.5rem',
                borderBottom: !isLast ? '1px solid var(--border-color)' : 'none',
                background: isPK ? 'rgba(234, 179, 8, 0.15)' : isFK ? 'rgba(59, 130, 246, 0.15)' : 'transparent',
                height: '28px',
                boxSizing: 'border-box'
            }}
        >
            <div style={{ display: 'flex', alignItems: 'center', gap: '0.4rem' }}>
                {isPK && <RiKey2Line size={11} style={{ color: '#eab308' }} />}
                {isFK && <RiLink size={11} style={{ color: '#3b82f6' }} />}
                <span style={{ color: 'var(--text-primary)', fontWeight: isPK ? 600 : 400 }}>
                    {col.name}
                </span>
            </div>
            <span style={{ color: 'var(--text-secondary)', fontSize: '0.65rem', fontFamily: 'monospace' }}>
                {col.type_name}
            </span>
        </div>
    );
};

const TableHeader = ({ label, onClick }: { label: string; onClick?: (name: string) => void }) => (
    <div
        style={{
            background: 'var(--accent-primary)',
            color: 'var(--bg-primary)',
            padding: '0.6rem 0.75rem',
            fontWeight: 600,
            fontSize: '0.85rem',
            cursor: 'pointer',
            display: 'flex',
            alignItems: 'center',
            gap: '0.5rem',
            borderRadius: '8px 8px 0 0',
            justifyContent: 'space-between',
            height: '44px',
            boxSizing: 'border-box'
        }}
        onClick={() => onClick?.(label)}
        title="Click to open table data"
    >
        <div style={{ display: 'flex', alignItems: 'center', gap: '0.5rem' }}>
            <RiTableLine size={14} style={{ opacity: 0.8 }} />
            {label}
        </div>
    </div>
);

const ToggleRow = ({ hasHiddenCount, expanded, onToggle }: { hasHiddenCount: number, expanded: boolean, onToggle: () => void }) => (
    <div
        onClick={(e) => { e.stopPropagation(); onToggle(); }}
        style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            padding: '0.3rem',
            cursor: 'pointer',
            color: 'var(--text-secondary)',
            fontSize: '0.7rem',
            borderTop: '1px solid var(--border-color)',
            background: 'var(--bg-tertiary)'
        }}
    >
        {expanded ? (
            <>
                <RiArrowUpSLine size={12} style={{ marginRight: 4 }} /> Show Less
            </>
        ) : (
            <>
                <RiArrowDownSLine size={12} style={{ marginRight: 4 }} /> {hasHiddenCount} More Columns
            </>
        )}
    </div>
);

// Main TableNode Component
const TableNode = ({ data }: { data: { label: string; columns: ColumnSchema[]; connectedColumns: string[]; sourceHandleSides: ColumnHandleSides; targetHandleSides: ColumnHandleSides; onTableClick?: (name: string) => void } }) => {
    const {
        label,
        columns,
        connectedColumns,
        sourceHandleSides,
        targetHandleSides,
        onTableClick,
    } = data;
    const [expanded, setExpanded] = useState(false);
    const nodeId = useNodeId();
    const updateNodeInternals = useUpdateNodeInternals();
    const cardRef = useRef<HTMLDivElement>(null);
    const handleConfigurationKey = useMemo(
        () => JSON.stringify([sourceHandleSides, targetHandleSides]),
        [sourceHandleSides, targetHandleSides],
    );

    const { visibleColumns, hiddenCount } = useMemo(
        () => categorizeColumns(columns, expanded, connectedColumns),
        [columns, connectedColumns, expanded],
    );

    // React Flow caches handle coordinates. Refresh them after the number of
    // visible column handles changes so relationship endpoints do not remain
    // at stale row positions after expanding or collapsing a table.
    useEffect(() => {
        if (!nodeId) return;
        let secondFrame = 0;
        const refresh = () => updateNodeInternals(nodeId);
        const firstFrame = requestAnimationFrame(() => {
            secondFrame = requestAnimationFrame(refresh);
        });
        const observer = new ResizeObserver(refresh);
        if (cardRef.current) observer.observe(cardRef.current);

        return () => {
            cancelAnimationFrame(firstFrame);
            cancelAnimationFrame(secondFrame);
            observer.disconnect();
        };
    }, [
        handleConfigurationKey,
        nodeId,
        updateNodeInternals,
        visibleColumns.length,
    ]);

    return (
        <div
            ref={cardRef}
            style={{
                background: 'var(--bg-secondary)',
                border: '1px solid var(--border-color)',
                borderRadius: '8px',
                width: '100%',
                boxSizing: 'border-box',
                overflow: 'visible',
                boxShadow: '0 4px 12px rgba(0,0,0,0.3)',
                position: 'relative'
            }}
        >
            <TableHandles
                columns={visibleColumns}
                sourceHandleSides={sourceHandleSides}
                targetHandleSides={targetHandleSides}
            />
            <TableHeader label={label} onClick={onTableClick} />

            <div style={{ overflowY: 'visible', overflowX: 'hidden' }}>
                {visibleColumns.map((col, idx) => (
                    <ColumnRow key={col.name} col={col} isLast={idx === visibleColumns.length - 1 && hiddenCount === 0} />
                ))}

                {(hiddenCount > 0 || expanded) && (
                    <ToggleRow
                        hasHiddenCount={hiddenCount}
                        expanded={expanded}
                        onToggle={() => setExpanded(!expanded)}
                    />
                )}
            </div>
        </div>
    );
};

const nodeTypes = { tableNode: TableNode };

type CircuitEdgeData = {
    sourceColumn: string;
    targetTable: string;
    targetColumn: string;
    sourceSide: HandleSide;
    targetSide: HandleSide;
    sourceRowIndex: number;
    targetRowIndex: number;
    trunkOffset: number;
    focused?: boolean;
};

/**
 * A compact, PCB-style relationship line. Each relationship receives its own
 * deterministic lane so unrelated colored edges never share a trunk.
 */
const CircuitEdge = ({
    source,
    target,
    sourceX: measuredSourceX,
    sourceY: measuredSourceY,
    targetX: measuredTargetX,
    targetY: measuredTargetY,
    markerEnd,
    style,
    data,
    selected,
}: EdgeProps<Edge<CircuitEdgeData>>) => {
    const [hovered, setHovered] = useState(false);
    const sourceNode = useInternalNode(source);
    const targetNode = useInternalNode(target);

    // React Flow's handle cache can briefly retain coordinates from a
    // previous render in WebKit, which leaves a visible gap between a table
    // and the first edge segment. Column rows have a fixed layout, so derive
    // endpoints from the live node bounds instead of the cached handle box.
    const getColumnEndpoint = (
        node: ReturnType<typeof useInternalNode>,
        side: HandleSide | undefined,
        rowIndex: number | undefined,
        fallbackX: number,
        fallbackY: number,
    ) => {
        if (!node || side === undefined || rowIndex === undefined || rowIndex < 0) {
            return { x: fallbackX, y: fallbackY };
        }

        const { x, y } = node.internals.positionAbsolute;
        return {
            // The node and card both have this explicit width. Do not use
            // node.measured.width here: that is the value WebKit occasionally
            // leaves stale and is the reason origin segments appeared detached.
            x: side === 'right' ? x + TABLE_NODE_WIDTH : x,
            y:
                y +
                TABLE_HEADER_HEIGHT +
                (rowIndex * TABLE_ROW_HEIGHT) +
                (TABLE_ROW_HEIGHT / 2),
        };
    };

    const sourceEndpoint = getColumnEndpoint(
        sourceNode,
        data?.sourceSide,
        data?.sourceRowIndex,
        measuredSourceX,
        measuredSourceY,
    );
    const targetEndpoint = getColumnEndpoint(
        targetNode,
        data?.targetSide,
        data?.targetRowIndex,
        measuredTargetX,
        measuredTargetY,
    );
    const sourceX = sourceEndpoint.x;
    const sourceY = sourceEndpoint.y;
    const targetX = targetEndpoint.x;
    const targetY = targetEndpoint.y;
    const direction = targetX >= sourceX ? 1 : -1;
    const horizontalDistance = Math.abs(targetX - sourceX);
    const corner = Math.min(18, Math.max(8, horizontalDistance / 8));
    const maximumTrunkOffset = Math.max(corner + 4, horizontalDistance - (corner * 2));
    const minimumTrunkOffset = Math.min(28, maximumTrunkOffset);
    const laneRatio = Math.max(0, Math.min(1, ((data?.trunkOffset ?? 72) - 36) / 72.01));
    const trunkOffset = minimumTrunkOffset +
        ((maximumTrunkOffset - minimumTrunkOffset) * laneRatio);
    const trunkX = targetX - (direction * trunkOffset);
    const verticalDistance = Math.abs(targetY - sourceY);
    const verticalDirection = targetY >= sourceY ? 1 : -1;
    const sourceHorizontalLength = Math.abs(trunkX - sourceX);
    const targetHorizontalLength = Math.abs(targetX - trunkX);
    const portLead = Math.min(16, horizontalDistance / 5);
    const sourceLeadX = sourceX + (direction * portLead);
    const targetLeadX = targetX - (direction * portLead);

    // Clamp the chamfer to every adjacent segment. This is important for
    // nearly-horizontal relationships: corners shrink to zero instead of
    // reversing direction and producing a Z-shaped loop.
    const chamfer = Math.min(
        corner,
        verticalDistance / 2,
        sourceHorizontalLength / 2,
        targetHorizontalLength / 2
    );
    const sourceCornerX = trunkX - (direction * chamfer);
    const targetCornerX = trunkX + (direction * chamfer);

    const forwardPath = [
        `M ${sourceX} ${sourceY}`,
        `L ${sourceLeadX} ${sourceY}`,
        `L ${sourceCornerX} ${sourceY}`,
        `L ${trunkX} ${sourceY + (verticalDirection * chamfer)}`,
        `L ${trunkX} ${targetY - (verticalDirection * chamfer)}`,
        `L ${targetCornerX} ${targetY}`,
        `L ${targetLeadX} ${targetY}`,
        `L ${targetX} ${targetY}`,
    ].join(' ');

    // Handle sides are selected after layout. Forward relationships leave on
    // the right and backward relationships leave on the left, so this same
    // bounded route works in either direction without clipped outer detours.
    const path = forwardPath;

    const labelDistance = Math.min(92, Math.max(52, sourceHorizontalLength * 0.34));
    const labelX = sourceX + (direction * labelDistance);
    const labelY = sourceY - 10;
    const label = data ? `→ ${data.targetTable}.${data.targetColumn}` : '';
    const emphasized = hovered || selected || data?.focused;
    const showLabel = hovered || selected;
    const visibleStrokeWidth = Number(style?.strokeWidth ?? 1.35);

    return (
        <g
            onMouseEnter={() => setHovered(true)}
            onMouseLeave={() => setHovered(false)}
        >
            <BaseEdge
                path={path}
                className="schema-edge-casing"
                style={{
                    stroke: 'var(--bg-primary)',
                    strokeWidth: visibleStrokeWidth + 3,
                    opacity: emphasized ? 0.98 : 0.82,
                    strokeLinejoin: 'round',
                    strokeLinecap: 'round',
                }}
                interactionWidth={0}
            />
            <BaseEdge
                path={path}
                markerEnd={markerEnd}
                style={{
                    ...style,
                    opacity: emphasized ? 1 : style?.opacity,
                    strokeWidth: emphasized ? 2.25 : style?.strokeWidth,
                    strokeLinejoin: 'round',
                    strokeLinecap: 'round',
                }}
                interactionWidth={16}
            />
            {label && (
                <EdgeLabelRenderer>
                    <div
                        className="schema-edge-label nodrag nopan"
                        style={{
                            position: 'absolute',
                            transform: `translate(-50%, -50%) translate(${labelX}px, ${labelY}px)`,
                            opacity: showLabel ? 1 : 0,
                            zIndex: 1001,
                        }}
                    >
                        {label}
                    </div>
                </EdgeLabelRenderer>
            )}
        </g>
    );
};

const edgeTypes = { circuit: CircuitEdge };

// Deterministic FNV-1a hash: the same relationship endpoint always receives
// the same hue, across renders and application launches.
const stableStringHash = (value: string) => {
    let hash = 0x811c9dc5;
    for (let index = 0; index < value.length; index += 1) {
        hash ^= value.charCodeAt(index);
        hash = Math.imul(hash, 0x01000193);
    }
    return hash >>> 0;
};

// Hand-picked colors maintain useful perceptual distance on both the light and
// dark themes. A relationship hashes into this palette and then probes for a
// color not already used by another relationship touching either table.
const RELATIONSHIP_PALETTE = [
    '#2563eb', // blue
    '#dc2626', // red
    '#059669', // emerald
    '#d97706', // amber
    '#7c3aed', // violet
    '#db2777', // pink
    '#0891b2', // cyan
    '#65a30d', // lime
    '#ea580c', // orange
    '#4f46e5', // indigo
    '#0d9488', // teal
    '#c026d3', // fuchsia
    '#b91c1c', // dark red
    '#0284c7', // sky
    '#9333ea', // purple
    '#15803d', // green
    '#ca8a04', // gold
    '#e11d48', // rose
] as const;

const chooseRelationshipColor = (
    relationshipKey: string,
    sourceTable: string,
    targetTable: string,
    colorsByTable: Map<string, Set<number>>,
) => {
    const sourceColors = colorsByTable.get(sourceTable) ?? new Set<number>();
    const targetColors = colorsByTable.get(targetTable) ?? new Set<number>();
    const baseIndex = stableStringHash(relationshipKey) % RELATIONSHIP_PALETTE.length;
    let chosenIndex = baseIndex;

    // Seven is coprime with the palette length, so every color is considered.
    for (let attempt = 0; attempt < RELATIONSHIP_PALETTE.length; attempt += 1) {
        const candidate = (baseIndex + (attempt * 7)) % RELATIONSHIP_PALETTE.length;
        if (!sourceColors.has(candidate) && !targetColors.has(candidate)) {
            chosenIndex = candidate;
            break;
        }
    }

    sourceColors.add(chosenIndex);
    targetColors.add(chosenIndex);
    colorsByTable.set(sourceTable, sourceColors);
    colorsByTable.set(targetTable, targetColors);
    return RELATIONSHIP_PALETTE[chosenIndex];
};

const stableRelationshipLane = (relationshipKey: string) => {
    const hash = stableStringHash(relationshipKey);
    // Use a continuous range rather than a small set of lane numbers. This
    // prevents differently colored endpoints from landing on the same trunk.
    return 36 + ((hash % 7201) / 100);
};

// Helper to generate graph elements
const calculateNodesAndEdges = (tables: string[], tableSchemas: Record<string, ColumnSchema[]>, onTableClick?: (name: string) => void) => {
    const referencedColumnsByTable = new Map<string, Set<string>>();
    tables.forEach((tableName) => {
        (tableSchemas[tableName] || []).forEach((column) => {
            if (!column.foreign_key) return;
            const matchedTable = tables.find(
                (candidate) =>
                    candidate.toLowerCase() ===
                    column.foreign_key!.referenced_table.toLowerCase(),
            );
            if (!matchedTable) return;
            const columns = referencedColumnsByTable.get(matchedTable) ?? new Set<string>();
            columns.add(column.foreign_key.referenced_column);
            referencedColumnsByTable.set(matchedTable, columns);
        });
    });

    // Create raw nodes (positions will be set by dagre)
    const rawNodes: Node[] = tables.map((tableName) => ({
        id: tableName,
        type: 'tableNode',
        position: { x: 0, y: 0 },
        // Keep React Flow's measured wrapper and the visible card on the same
        // fixed width. WebKit can otherwise retain a wider auto-measured
        // wrapper, causing sourceX to sit away from the visible right handle.
        style: { width: TABLE_NODE_WIDTH },
        data: {
            label: tableName,
            columns: tableSchemas[tableName] || [],
            connectedColumns: Array.from(referencedColumnsByTable.get(tableName) ?? []),
            sourceHandleSides: {},
            targetHandleSides: {},
            onTableClick
        }
    }));

    // Collect relationships first so deterministic sorting and color conflict
    // resolution produce the same result across application launches.
    const rawEdges: Edge[] = [];
    const relationships: Array<{
        sourceTable: string;
        sourceColumn: string;
        targetTable: string;
        targetColumn: string;
        key: string;
    }> = [];

    tables.forEach(tableName => {
        const schema = tableSchemas[tableName] || [];
        schema.forEach(col => {
            if (col.foreign_key) {
                const { referenced_table, referenced_column } = col.foreign_key;

                // Find the actual table name (handling case sensitivity if needed)
                const matchedTable = tables.find(t => t.toLowerCase() === referenced_table.toLowerCase());

                if (matchedTable) {
                    const relationshipKey =
                        `${tableName.toLowerCase()}.${col.name.toLowerCase()}` +
                        `->${matchedTable.toLowerCase()}.${referenced_column.toLowerCase()}`;
                    relationships.push({
                        sourceTable: tableName,
                        sourceColumn: col.name,
                        targetTable: matchedTable,
                        targetColumn: referenced_column,
                        key: relationshipKey,
                    });
                }
            }
        });
    });

    const colorsByTable = new Map<string, Set<number>>();
    relationships
        .sort((left, right) => left.key.localeCompare(right.key))
        .forEach((relationship) => {
            const relationshipColor = chooseRelationshipColor(
                relationship.key,
                relationship.sourceTable,
                relationship.targetTable,
                colorsByTable,
            );

            rawEdges.push({
                id: relationship.key,
                source: relationship.sourceTable,
                sourceHandle: `${relationship.sourceColumn}-source-right`,
                target: relationship.targetTable,
                targetHandle: `${relationship.targetColumn}-target-left`,
                type: 'circuit',
                animated: false,
                interactionWidth: 16,
                data: {
                    sourceColumn: relationship.sourceColumn,
                    targetTable: relationship.targetTable,
                    targetColumn: relationship.targetColumn,
                    trunkOffset: stableRelationshipLane(relationship.key),
                },
                style: { stroke: relationshipColor, strokeWidth: 1.6, opacity: 0.62 },
                markerEnd: {
                    type: MarkerType.ArrowClosed,
                    color: relationshipColor,
                    width: 14,
                    height: 14,
                },
            } as Edge);
        });

    // Apply Dagre first, then select the physical side of every endpoint from
    // the final node positions. This keeps all paths inside their endpoint
    // bounds, including cycle/back edges.
    const { nodes: lNodes, edges: lEdges } = getLayoutedElements(rawNodes, rawEdges, 'LR');
    const nodesById = new Map(lNodes.map((node) => [node.id, node]));
    const sourceSidesByTable = new Map<string, Map<string, Set<HandleSide>>>();
    const targetSidesByTable = new Map<string, Map<string, Set<HandleSide>>>();

    const rememberSide = (
        destination: Map<string, Map<string, Set<HandleSide>>>,
        table: string,
        column: string,
        side: HandleSide,
    ) => {
        const columns = destination.get(table) ?? new Map<string, Set<HandleSide>>();
        const sides = columns.get(column) ?? new Set<HandleSide>();
        sides.add(side);
        columns.set(column, sides);
        destination.set(table, columns);
    };

    const routedEdges = lEdges.map((edge) => {
        const edgeData = edge.data as CircuitEdgeData;
        const sourceNode = nodesById.get(edge.source);
        const targetNode = nodesById.get(edge.target);
        const backwards = Boolean(
            sourceNode && targetNode && targetNode.position.x < sourceNode.position.x,
        );
        const sourceSide: HandleSide = backwards ? 'left' : 'right';
        const targetSide: HandleSide = backwards ? 'right' : 'left';

        rememberSide(
            sourceSidesByTable,
            edge.source,
            edgeData.sourceColumn,
            sourceSide,
        );
        rememberSide(
            targetSidesByTable,
            edge.target,
            edgeData.targetColumn,
            targetSide,
        );

        const sourceColumns = categorizeColumns(
            (sourceNode?.data?.columns as ColumnSchema[] | undefined) ?? [],
            false,
            (sourceNode?.data?.connectedColumns as string[] | undefined) ?? [],
        ).visibleColumns;
        const targetColumns = categorizeColumns(
            (targetNode?.data?.columns as ColumnSchema[] | undefined) ?? [],
            false,
            (targetNode?.data?.connectedColumns as string[] | undefined) ?? [],
        ).visibleColumns;
        const sourceRowIndex = sourceColumns.findIndex(
            (column) =>
                column.name.toLowerCase() === edgeData.sourceColumn.toLowerCase(),
        );
        const targetRowIndex = targetColumns.findIndex(
            (column) =>
                column.name.toLowerCase() === edgeData.targetColumn.toLowerCase(),
        );

        return {
            ...edge,
            sourceHandle: `${edgeData.sourceColumn}-source-${sourceSide}`,
            targetHandle: `${edgeData.targetColumn}-target-${targetSide}`,
            data: {
                ...edgeData,
                sourceSide,
                targetSide,
                sourceRowIndex,
                targetRowIndex,
            },
        };
    });

    const serializeSides = (
        source: Map<string, Set<HandleSide>> | undefined,
    ): ColumnHandleSides => {
        if (!source) return {};
        return Object.fromEntries(
            Array.from(source.entries()).map(([column, sides]) => [
                column,
                Array.from(sides).sort(),
            ]),
        );
    };

    const routedNodes = lNodes.map((node) => ({
        ...node,
        data: {
            ...node.data,
            sourceHandleSides: serializeSides(sourceSidesByTable.get(node.id)),
            targetHandleSides: serializeSides(targetSidesByTable.get(node.id)),
        },
    }));

    return { layoutedNodes: routedNodes, layoutedEdges: routedEdges };
};

export const SchemaVisualizer: React.FC<SchemaVisualizerProps> = ({
    tables,
    tableSchemas,
    onTableClick,
    onDownload
}) => {
    const canvasRef = useRef<HTMLDivElement>(null);

    // Generate raw nodes and edges first, then apply layout
    const { layoutedNodes, layoutedEdges } = useMemo(
        () => calculateNodesAndEdges(tables, tableSchemas, onTableClick),
        [tables, tableSchemas, onTableClick]
    );

    const [nodes, setNodes, onNodesChange] = useNodesState(layoutedNodes);
    const [edges, setEdges, onEdgesChange] = useEdgesState(layoutedEdges);
    const [focusedNode, setFocusedNode] = useState<string | null>(null);

    useEffect(() => {
        setFocusedNode(null);
        setNodes(layoutedNodes);
        setEdges(layoutedEdges);
    }, [layoutedNodes, layoutedEdges, setNodes, setEdges]);

    useEffect(() => {
        const canvas = canvasRef.current;
        if (!canvas) return;

        // Chromium maps trackpad pinch to Ctrl+wheel. Prevent the webview from
        // zooming the entire application while React Flow handles the gesture.
        const preventApplicationZoom = (event: WheelEvent) => {
            if (event.ctrlKey || event.metaKey) event.preventDefault();
        };
        const preventGestureZoom = (event: Event) => event.preventDefault();

        canvas.addEventListener('wheel', preventApplicationZoom, { passive: false });
        canvas.addEventListener('gesturestart', preventGestureZoom, { passive: false });
        canvas.addEventListener('gesturechange', preventGestureZoom, { passive: false });
        return () => {
            canvas.removeEventListener('wheel', preventApplicationZoom);
            canvas.removeEventListener('gesturestart', preventGestureZoom);
            canvas.removeEventListener('gesturechange', preventGestureZoom);
        };
    }, []);

    const focusRelationships = useCallback((nodeId: string | null) => {
        setFocusedNode(nodeId);
        setEdges(currentEdges => currentEdges.map(edge => {
            const connected = !nodeId || edge.source === nodeId || edge.target === nodeId;
            return {
                ...edge,
                data: {
                    ...edge.data,
                    focused: Boolean(nodeId && connected),
                },
                style: {
                    ...edge.style,
                    opacity: nodeId ? (connected ? 1 : 0.045) : 0.62,
                    strokeWidth: nodeId && connected ? 2.35 : 1.6,
                },
                zIndex: nodeId && connected ? 5 : 0,
            };
        }));
        setNodes(currentNodes => currentNodes.map(node => {
            if (!nodeId) return { ...node, style: { ...node.style, opacity: 1 } };
            const related = node.id === nodeId || layoutedEdges.some(
                edge => (edge.source === nodeId && edge.target === node.id) ||
                    (edge.target === nodeId && edge.source === node.id)
            );
            return { ...node, style: { ...node.style, opacity: related ? 1 : 0.28 } };
        }));
    }, [layoutedEdges, setEdges, setNodes]);

    // Dynamic styles
    const controlsStyle = {
        background: 'var(--bg-secondary)',
        border: '1px solid var(--border-color)',
        borderRadius: '8px',
        boxShadow: '0 4px 12px rgba(0,0,0,0.4)',
        padding: '2px', // Slight padding for the inner buttons
        display: 'flex',
        flexDirection: 'column' as const
    };

    return (
        <div ref={canvasRef} style={{ width: '100%', height: '100%', background: 'var(--bg-primary)', position: 'relative' }}>
            <style>{`
                .react-flow__controls button {
                    background: transparent !important;
                    border: none !important;
                    color: var(--text-primary) !important;
                    margin: 0 !important;
                    width: 32px !important;
                    height: 32px !important;
                    display: flex !important;
                    align-items: center !important;
                    justify-content: center !important;
                }
                .react-flow__controls button:hover {
                    background: var(--bg-tertiary) !important;
                    border-radius: 4px !important;
                }
                .react-flow__controls button svg {
                    fill: var(--text-primary) !important;
                    width: 14px !important;
                    height: 14px !important;
                }
                .react-flow__edge-path {
                    transition: opacity 140ms ease, stroke-width 140ms ease;
                }
                .react-flow__node {
                    transition: opacity 140ms ease;
                }
                .schema-edge-label {
                    max-width: 150px;
                    overflow: hidden;
                    text-overflow: ellipsis;
                    white-space: nowrap;
                    padding: 2px 5px;
                    border: 1px solid color-mix(in srgb, var(--border-color) 70%, transparent);
                    border-radius: 4px;
                    background: color-mix(in srgb, var(--bg-secondary) 88%, transparent);
                    color: var(--text-secondary);
                    font: 9px/1.2 monospace;
                    pointer-events: none;
                    transition: opacity 120ms ease;
                    z-index: 1001;
                    box-shadow: 0 3px 10px rgba(0, 0, 0, 0.28);
                }
                .react-flow__edgelabel-renderer {
                    z-index: 1000 !important;
                    pointer-events: none;
                }
            `}</style>

            <ReactFlow
                nodes={nodes}
                edges={edges}
                onNodesChange={onNodesChange}
                onEdgesChange={onEdgesChange}
                onNodeClick={(_, node) => focusRelationships(focusedNode === node.id ? null : node.id)}
                onPaneClick={() => focusRelationships(null)}
                nodeTypes={nodeTypes}
                edgeTypes={edgeTypes}
                fitView
                fitViewOptions={{ padding: 0.18, minZoom: 0.12, maxZoom: 1 }}
                minZoom={0.1}
                maxZoom={2}
                defaultViewport={{ x: 0, y: 0, zoom: 0.8 }}
                proOptions={{ hideAttribution: true }}
                nodesDraggable={true}
                nodesConnectable={false}
                elementsSelectable={true}
                elevateEdgesOnSelect
                zoomOnPinch
                zoomOnScroll
                preventScrolling
                onlyRenderVisibleElements
            >
                <Background color="var(--border-color)" gap={20} />
                <MiniMap
                    pannable
                    zoomable
                    position="bottom-right"
                    nodeColor="var(--accent-primary)"
                    nodeStrokeColor="var(--border-color)"
                    maskColor="rgba(0, 0, 0, 0.42)"
                    style={{
                        background: 'var(--bg-secondary)',
                        border: '1px solid var(--border-color)',
                        borderRadius: 8,
                    }}
                />
                <Controls style={controlsStyle}>
                    {onDownload && (
                        <ControlButton onClick={onDownload} title="Save Image">
                            <RiDownloadLine />
                        </ControlButton>
                    )}
                </Controls>
            </ReactFlow>

        </div>
    );
};
