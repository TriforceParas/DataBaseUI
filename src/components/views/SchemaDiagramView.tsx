import React, { useRef } from 'react';
import { SchemaVisualizer } from '../editors/SchemaVisualizer';
import { type ColumnSchema } from '../../types/index';
import { captureSchemaScreenshot } from '../../utils/screenshotHelper';
import * as api from '../../api';

interface SchemaDiagramViewProps {
    tables: string[];
    tableSchemas: Record<string, ColumnSchema[]>;
    onTableClick: (tableName: string) => void;
    theme: string;
    setIsCapturing: (capturing: boolean) => void;
    addToast: (title: string, message: string, filePath?: string, type?: 'success' | 'error' | 'info') => void;
}

export const SchemaDiagramView: React.FC<SchemaDiagramViewProps> = ({
    tables,
    tableSchemas,
    onTableClick,
    theme,
    setIsCapturing,
    addToast,
}) => {
    const schemaContainerRef = useRef<HTMLDivElement>(null);

    const handleDownload = () => {
        if (schemaContainerRef.current) {
            setIsCapturing(true);

            api.openLoadingWindow().catch(console.error);

            setTimeout(() => {
                captureSchemaScreenshot(
                    schemaContainerRef.current!,
                    (filePath) => {
                        api.closeLoadingWindow().catch(console.error);
                        setIsCapturing(false);
                        addToast('Screenshot Saved', 'Click to open', filePath, 'success');
                    },
                    (error) => {
                        api.closeLoadingWindow().catch(console.error);
                        setIsCapturing(false);
                        addToast('Screenshot Failed', error, undefined, 'error');
                    }
                );
            }, 500);
        }
    };

    return (
        <div ref={schemaContainerRef} style={{ height: '100%', width: '100%' }}>
            <SchemaVisualizer
                tables={tables}
                tableSchemas={tableSchemas}
                onTableClick={onTableClick}
                theme={theme}
                onDownload={handleDownload}
            />
        </div>
    );
};
