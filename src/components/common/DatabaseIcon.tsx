import { BiLogoPostgresql } from 'react-icons/bi';
import { DiMsqlServer, DiMysql } from 'react-icons/di';
import { SiOracle, SiSqlite } from 'react-icons/si';
import { type DbType } from '../../types';

interface DatabaseIconProps {
    dbType: DbType;
    size?: number;
    /** Overrides the brand colour (e.g. `currentColor` for a faint watermark). */
    color?: string;
}

export const DatabaseIcon = ({ dbType, size = 24, color }: DatabaseIconProps) => {
    switch (dbType) {
        case 'postgres':
            return <BiLogoPostgresql size={size} color={color ?? '#336791'} aria-label="PostgreSQL" />;
        case 'sqlite':
            return <SiSqlite size={Math.round(size * 0.88)} color={color ?? '#003b57'} aria-label="SQLite" />;
        case 'mssql':
            return <DiMsqlServer size={size} color={color ?? '#cc2927'} aria-label="Microsoft SQL Server" />;
        case 'oracle':
            return <SiOracle size={size} color={color ?? '#c74634'} aria-label="Oracle Database" />;
        case 'mysql':
        default:
            return <DiMysql size={size} color={color ?? '#00758f'} aria-label="MySQL" />;
    }
};
